//! Text components: JSON in a string before 1.21.5, NBT since.

use cubit_json::Json;
use cubit_nbt::{Compound, List, Tag, TagKind};

/// 1.21.5: a text component stored as JSON in a string becomes the NBT the
/// game stores since: a plain text as a string, anything more as a
/// compound. Text that is not JSON is literal text, as the game reads it.
pub(crate) fn to_nbt(tag: &Tag) -> Tag {
    let Some(s) = tag.as_str() else { return tag.clone() };
    match cubit_json::parse(s.as_bytes()) {
        Ok(json) => simplify(json_to_nbt(&json)),
        Err(_) => Tag::String(s.into()),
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

/// A value inside a component stays as it is: only whole components are
/// simplified, and those are in `extra` and `with` lists (done there).
fn simplify_inner(tag: Tag) -> Tag {
    tag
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
        Json::Number(n) if n.fract() == 0.0 && *n >= f64::from(i32::MIN) && *n <= f64::from(i32::MAX) => {
            // Whole within range: checked above.
            #[allow(clippy::cast_possible_truncation)]
            let i = *n as i32;
            Tag::Int(i)
        }
        Json::Number(n) => Tag::Double(*n),
        Json::String(s) => Tag::String(s.as_str().into()),
        Json::Array(items) => {
            let tags: Vec<Tag> = items.iter().map(|j| simplify(json_to_nbt(j))).collect();
            mixed_list(tags)
        }
        Json::Object(entries) => {
            let mut c = Compound::new();
            for (k, v) in entries {
                let v = json_to_nbt(v);
                let (k, v) = match (k.as_str(), &v) {
                    ("clickEvent", Tag::Compound(e)) => ("click_event", Tag::Compound(click_up(e))),
                    ("hoverEvent", Tag::Compound(e)) => ("hover_event", Tag::Compound(hover_up(e))),
                    (k, _) => (k, v),
                };
                c.insert(k, if k == "extra" || k == "with" { v } else { simplify_inner(v) });
            }
            Tag::Compound(c)
        }
    }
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

fn click_up(e: &Compound) -> Compound {
    let mut out = e.clone();
    let action = e.get_str("action").unwrap_or_default();
    if let Some(v) = out.remove("value") {
        let page = v.as_str().and_then(|s| s.parse::<i32>().ok()).filter(|_| action == "change_page");
        out.insert(click_key(action), page.map_or(v, Tag::Int));
    }
    out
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
        Tag::Byte(b) => Json::Bool(*b != 0),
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
