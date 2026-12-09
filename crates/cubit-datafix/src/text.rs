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
                c.insert(k.as_str(), if k == "extra" || k == "with" { v } else { simplify_inner(v) });
            }
            Tag::Compound(c)
        }
    }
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
                c.iter().map(|(k, v)| (k.as_str().unwrap_or_default().to_owned(), nbt_to_json(v))).collect(),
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
