//! Text components: JSON in a string before 1.21.5, NBT since.

use cubit_json::Json;
use cubit_nbt::{Compound, List, Tag, TagKind};

/// 1.21.5: a text component stored as JSON in a string becomes the NBT the
/// game stores since: a plain text as a string, anything more as a
/// compound. Text its lenient parser refuses, or reads as null, is literal
/// text (`UnflattenTextComponentFix`), and so is one with a null in a list.
/// A bare number in a list, which the game's upgrade drops or leaves in a
/// form the game no longer reads, is a word, as it was shown before.
pub(crate) fn to_nbt(tag: &Tag) -> Tag {
    let Some(s) = tag.as_str() else { return tag.clone() };
    match cubit_json::parse_lenient_text(s) {
        Ok(Json::Null) | Err(_) => Tag::String(s.into()),
        Ok(json) if crate::old::holds_null(&json) => Tag::String(s.into()),
        Ok(json) => simplify(json_to_nbt(&json)),
    }
}

/// Back to JSON in a string.
pub(crate) fn to_json(tag: &Tag) -> Tag {
    match tag {
        Tag::String(s) if s.as_str().is_some() => {
            Tag::String(Json::String(s.as_str().unwrap_or_default().to_owned()).to_string().into())
        }
        Tag::String(_) => tag.clone(),
        other => Tag::String(nbt_to_json(other).to_string().into()),
    }
}

/// Whether a text, in either form, says nothing.
pub(crate) fn is_empty(tag: &Tag) -> bool {
    match tag {
        Tag::String(s) => {
            let s = s.as_str().unwrap_or_default();
            s.is_empty() || s == "\"\"" || s == r#"{"text":""}"#
        }
        Tag::Compound(c) => c.get_str("text") == Some("") && c.len() == 1,
        _ => false,
    }
}

/// `{"text": x}` with nothing else is the plain text `x`, as the game writes it.
fn simplify(tag: Tag) -> Tag {
    if let Tag::Compound(c) = &tag
        && c.len() == 1
        && let Some(t) = c.get("text").filter(|t| t.as_str().is_some())
    {
        return t.clone();
    }
    tag
}

fn json_to_nbt(json: &Json) -> Tag {
    match json {
        Json::Null => Tag::String("".into()),
        Json::Bool(b) => Tag::Byte(i8::from(*b)),
        Json::Number(n) => number(*n),
        Json::String(s) => Tag::String(s.as_str().into()),
        Json::Array(items) => mixed_list(items.iter().map(|j| simplify(json_to_nbt(j))).collect()),
        Json::Object(entries) => {
            let mut c = Compound::new();
            for (k, v) in entries {
                if k == "hoverEvent"
                    && let Some(e) = old_hover(v)
                {
                    c.insert("hover_event", Tag::Compound(e));
                    continue;
                }
                let v = json_to_nbt(v);
                let (k, v) = match (k.as_str(), &v) {
                    ("clickEvent", Tag::Compound(e)) => match click_up(e) {
                        Some(e) => ("click_event", Tag::Compound(e)),
                        None => continue,
                    },
                    ("hoverEvent", Tag::Compound(e)) => ("hover_event", Tag::Compound(hover_up(e))),
                    (k, _) => (k, v),
                };
                c.insert(k, v);
            }
            Tag::Compound(c)
        }
    }
}

/// A number in the smallest tag that holds it, as the game's
/// `JsonOps.convertTo` makes it.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn number(n: f64) -> Tag {
    // Every whole number below 2^63 is an i64.
    if n.fract() == 0.0 && n.abs() < i64::MAX as f64 {
        let n = n as i64;
        if let Ok(n) = i8::try_from(n) {
            return Tag::Byte(n);
        }
        if let Ok(n) = i16::try_from(n) {
            return Tag::Short(n);
        }
        return i32::try_from(n).map_or(Tag::Long(n), Tag::Int);
    }
    #[allow(clippy::float_cmp)]
    if f64::from(n as f32) == n { Tag::Float(n as f32) } else { Tag::Double(n) }
}

/// What a click does since 1.21.5: its value under a name of the action's own.
fn click_key(action: &str) -> &'static str {
    match action {
        "open_url" => "url",
        "open_file" => "path",
        "run_command" | "suggest_command" => "command",
        "change_page" => "page",
        _ => "value",
    }
}

/// `None` for what 1.21.5 no longer takes: a link that is no web address, a
/// command with characters chat has not, a page that is no number. The game
/// drops the click then, as it would refuse the whole text over it.
fn click_up(e: &Compound) -> Option<Compound> {
    let mut out = e.clone();
    let action = e.get_str("action").unwrap_or_default();
    let value = out.remove("value");
    let said = value.as_ref().and_then(Tag::as_str).unwrap_or_default();
    match action {
        "open_url" if !is_web_address(said) => return None,
        "run_command" | "suggest_command" if said.chars().any(|c| c < ' ' || c == '\u{7f}' || c == '§') => {
            return None;
        }
        "change_page" => {
            let page = match value? {
                Tag::String(s) => s.as_str()?.parse::<i32>().ok()?,
                n => i32::try_from(n.as_i64()?).ok()?,
            };
            out.insert("page", Tag::Int(page.max(1)));
            return Some(out);
        }
        _ => {}
    }
    if let Some(v) = value {
        out.insert(click_key(action), v);
    }
    Some(out)
}

/// Whether `url` is an address of `http` or `https` Java's `URI` takes.
fn is_web_address(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    let escaped = |rest: &str| {
        rest.split('%').skip(1).all(|p| p.len() >= 2 && p.bytes().take(2).all(|b| b.is_ascii_hexdigit()))
    };
    let taken = |c: char| !c.is_control() && !c.is_whitespace() && !r#""<>\^`{|}"#.contains(c);
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.is_empty()
        && rest != "//"
        && rest.chars().all(taken)
        && escaped(rest)
}

fn click_down(e: &Compound) -> Compound {
    let mut out = e.clone();
    let action = e.get_str("action").unwrap_or_default();
    if let Some(v) = out.remove(click_key(action)) {
        let v = v.as_i64().map_or(v, |n| Tag::String(n.to_string().as_str().into()));
        out.insert("value", v);
    }
    out
}

/// A hover of before 1.16 over an item or an entity, which it held as the
/// commands' notation in `value`: the game shows that as words since 1.21.5
/// (`LegacyHoverEventFix`), the event as JSON. `None` for any other.
fn old_hover(event: &Json) -> Option<Compound> {
    event.get("value")?;
    if event.get("action").and_then(Json::as_str) == Some("show_text") {
        return None;
    }
    let mut out = Compound::new();
    out.insert("action", Tag::String("show_text".into()));
    out.insert("value", Tag::String(format!("Legacy hoverEvent: {}", stable(event)).as_str().into()));
    Some(out)
}

/// `json` with the keys of its objects in order.
fn stable(json: &Json) -> Json {
    match json {
        Json::Array(items) => Json::Array(items.iter().map(stable).collect()),
        Json::Object(entries) => {
            let mut entries: Vec<_> = entries.iter().map(|(k, v)| (k.clone(), stable(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Json::Object(entries)
        }
        other => other.clone(),
    }
}

/// What shows under the pointer: `contents` (`value` before 1.16), whose
/// parts 1.21.5 keeps in the event itself for an item and an entity.
fn hover_up(e: &Compound) -> Compound {
    let mut out = e.clone();
    let shown = out.remove("contents").or_else(|| out.remove("value"));
    match (e.get_str("action"), shown) {
        (Some("show_item"), Some(Tag::String(id))) => _ = out.insert("id", Tag::String(id)),
        (Some("show_item"), Some(Tag::Compound(item))) => {
            for (k, v) in item.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
        (Some("show_entity"), Some(Tag::Compound(entity))) => {
            for (k, v) in entity.iter() {
                let k = match k.as_str() {
                    Some("type") => "id".into(),
                    Some("id") => "uuid".into(),
                    _ => k.clone(),
                };
                out.insert(k, v.clone());
            }
        }
        (_, Some(v)) => _ = out.insert("value", simplify(v)),
        _ => {}
    }
    out
}

fn hover_down(e: &Compound) -> Compound {
    let action = e.get_str("action").unwrap_or_default();
    let mut out = Compound::new();
    out.insert("action", Tag::String(action.into()));
    if let Some(v) = e.get("value") {
        out.insert("contents", v.clone());
        return out;
    }
    let mut contents = Compound::new();
    for (k, v) in e.iter().filter(|(k, _)| k.as_str() != Some("action")) {
        let k = match (action, k.as_str()) {
            ("show_entity", Some("id")) => "type".into(),
            ("show_entity", Some("uuid")) => "id".into(),
            _ => k.clone(),
        };
        contents.insert(k, v.clone());
    }
    out.insert("contents", Tag::Compound(contents));
    out
}

/// A list of tags, wrapping each item that is not a compound as `{"": item}`
/// when the kinds are mixed, as NBT lists hold one kind.
fn mixed_list(tags: Vec<Tag>) -> Tag {
    if tags.is_empty() {
        return Tag::List(List::empty(TagKind::End));
    }
    let kind = tags[0].kind();
    if tags.iter().all(|t| t.kind() == kind) {
        return Tag::List(List::from_items(tags).unwrap_or_else(|_| List::empty(TagKind::End)));
    }
    let wrapped = tags
        .into_iter()
        .map(|t| match t {
            Tag::Compound(c) => Tag::Compound(c),
            other => {
                let mut c = Compound::new();
                c.insert("", other);
                Tag::Compound(c)
            }
        })
        .collect();
    Tag::List(List::from_items(wrapped).unwrap_or_else(|_| List::empty(TagKind::Compound)))
}

fn nbt_to_json(tag: &Tag) -> Json {
    match tag {
        // A truth value, which only 0 and 1 can be.
        Tag::Byte(b @ (0 | 1)) => Json::Bool(*b == 1),
        Tag::Byte(n) => Json::Number(f64::from(*n)),
        Tag::Short(n) => Json::Number(f64::from(*n)),
        Tag::Int(n) => Json::Number(f64::from(*n)),
        // Text components hold no numbers this large.
        #[allow(clippy::cast_precision_loss)]
        Tag::Long(n) => Json::Number(*n as f64),
        Tag::Float(n) => Json::Number(f64::from(*n)),
        Tag::Double(n) => Json::Number(*n),
        Tag::String(s) => Json::String(s.as_str().unwrap_or_default().to_owned()),
        Tag::List(l) => Json::Array(l.iter().map(nbt_to_json).collect()),
        Tag::Compound(c) => {
            // An item wrapped for a mixed list is the item itself.
            if c.len() == 1
                && let Some(inner) = c.get("")
            {
                return nbt_to_json(inner);
            }
            Json::Object(
                c.iter()
                    .map(|(k, v)| match (k.as_str().unwrap_or_default(), v) {
                        ("click_event", Tag::Compound(e)) => {
                            ("clickEvent".to_owned(), nbt_to_json(&Tag::Compound(click_down(e))))
                        }
                        ("hover_event", Tag::Compound(e)) => {
                            ("hoverEvent".to_owned(), nbt_to_json(&Tag::Compound(hover_down(e))))
                        }
                        // What fills in a translation: the game shows a byte as the number it is.
                        ("with", Tag::List(l)) => {
                            let part = |t: &Tag| {
                                let t = t
                                    .as_compound()
                                    .filter(|c| c.len() == 1)
                                    .and_then(|c| c.get(""))
                                    .unwrap_or(t);
                                match t {
                                    Tag::Byte(n) => Json::Number(f64::from(*n)),
                                    t => nbt_to_json(t),
                                }
                            };
                            ("with".to_owned(), Json::Array(l.iter().map(part).collect()))
                        }
                        (k, v) => (k.to_owned(), nbt_to_json(v)),
                    })
                    .collect(),
            )
        }
        Tag::ByteArray(v) => Json::Array(v.iter().map(|b| Json::Number(f64::from(*b))).collect()),
        Tag::IntArray(v) => Json::Array(v.iter().map(|b| Json::Number(f64::from(*b))).collect()),
        #[allow(clippy::cast_precision_loss)]
        Tag::LongArray(v) => Json::Array(v.iter().map(|b| Json::Number(*b as f64)).collect()),
    }
}

/// A list of texts, wrapping plain ones as `{"": text}` when compounds are among them.
pub(crate) fn list_of(items: Vec<Tag>) -> Tag {
    mixed_list(items)
}
