//! An item stack's extra data that Cubit shows and changes: its custom name
//! and lore, its enchantments, its damage and whether it is unbreakable.
//! Everything else a stack holds is kept as it is.
//!
//! Where the game keeps them changed twice:
//!
//! - Before 1.20.5 they are in the stack's `tag`: `display.Name` (a text
//!   component as JSON), `display.Lore` (a list of them; plain strings in
//!   1.13), `Enchantments` (a list of `{id, lvl}`, `lvl` a short; an
//!   enchanted book's are `StoredEnchantments`), `Damage` (an int) and
//!   `Unbreakable` (1b).
//! - From 1.20.5 they are `components`: `minecraft:custom_name` and
//!   `minecraft:lore` (JSON in strings), `minecraft:enchantments` (or
//!   `minecraft:stored_enchantments`) as `{levels: {id: level}}`,
//!   `minecraft:damage` (an int) and `minecraft:unbreakable` (`{}`).
//! - From 1.21.5 text components are NBT, a plain text a string and styled
//!   text a compound, and the enchantments are the map of levels itself.
//!
//! Which form a stack is in is read from the stack (`components` or `tag`,
//! else `count` or `Count`); which of the component forms, from the data
//! version of the file it is in, which is what the game reads it by.

use cubit_json::Json;
use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::Result;
use crate::world_data::data_error;

/// The first data version whose text components are NBT and whose
/// enchantments are the map of levels itself (1.21.5).
pub(crate) const NBT_TEXT_FORM: i32 = 4325;
/// The first data version whose lore lines are text components (1.14);
/// 1.13 keeps plain strings.
const JSON_LORE_FORM: i32 = 1952;
/// The first data version whose text may be coloured by `#rrggbb` (1.16).
const HEX_COLOUR_FORM: i32 = 2566;
/// The most lore lines the game keeps (its codec's limit since 1.20.5).
pub const MAX_LORE_LINES: usize = 256;

/// The colours a text can be given by name, as the game names them.
pub const COLOUR_NAMES: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// A line of text with one style for all of it: a custom name or a lore
/// line as the game draws it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TextLine {
    pub text: String,
    /// A colour name of [`COLOUR_NAMES`] or `#rrggbb`; none for the game's
    /// own (a name in its rarity's colour, lore in dark purple).
    pub color: Option<String>,
    pub bold: bool,
    /// The game draws custom names and lore in italics unless told not to.
    pub italic: bool,
}

impl TextLine {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), color: None, bold: false, italic: true }
    }
}

/// A stack's extra data as Cubit shows it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ItemDetails {
    pub name: Option<TextLine>,
    /// True when the name holds more than one style, or text that is not
    /// plain (a translated key, a score): `name` is then its plain text, and
    /// changing it replaces all of it.
    pub name_rich: bool,
    pub lore: Vec<TextLine>,
    /// As `name_rich`, for any line of the lore.
    pub lore_rich: bool,
    /// The enchantments with their levels, as stored; an enchanted book's
    /// are the ones it holds to give.
    pub enchantments: Vec<(String, i32)>,
    /// The damage stored; none when the stack keeps none (unworn).
    pub damage: Option<i32>,
    /// A `max_damage` of the stack's own (since 1.20.5), which the game
    /// uses in place of the item's.
    pub max_damage: Option<i32>,
    pub unbreakable: bool,
    /// The keys of everything else the stack holds, kept as they are, such
    /// as `minecraft:dyed_color` or `display.color`.
    pub other: Vec<String>,
}

/// What to change of a stack's extra data; `None` leaves a part as it is.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DetailsEdit {
    /// `Some(None)` takes the custom name away.
    pub name: Option<Option<TextLine>>,
    pub lore: Option<Vec<TextLine>>,
    /// The whole list: what is not in it goes.
    pub enchantments: Option<Vec<(String, u8)>>,
    pub damage: Option<u32>,
    pub unbreakable: Option<bool>,
}

impl DetailsEdit {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.lore.is_none()
            && self.enchantments.is_none()
            && self.damage.is_none()
            && self.unbreakable.is_none()
    }
}

/// How a stack keeps its extra data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// In `tag`, before 1.20.5; `json_lore` from 1.14.
    Tag { json_lore: bool },
    /// In `components`; `nbt` from 1.21.5 (NBT text, the map of levels itself).
    Components { nbt: bool },
}

fn form_of(stack: &Compound, file_version: i32) -> Form {
    let components = if stack.contains_key("components") {
        true
    } else if stack.contains_key("tag") {
        false
    } else if stack.contains_key("count") {
        true
    } else if stack.contains_key("Count") {
        false
    } else {
        file_version >= crate::player_data::COUNT_FORM
    };
    if components {
        Form::Components { nbt: file_version >= NBT_TEXT_FORM }
    } else {
        Form::Tag { json_lore: file_version >= JSON_LORE_FORM }
    }
}

const BOOK: &str = "minecraft:enchanted_book";

fn enchantment_keys(id: &str, form: Form) -> &'static str {
    match (id == BOOK, form) {
        (true, Form::Tag { .. }) => "StoredEnchantments",
        (false, Form::Tag { .. }) => "Enchantments",
        (true, Form::Components { .. }) => "minecraft:stored_enchantments",
        (false, Form::Components { .. }) => "minecraft:enchantments",
    }
}

// ----- Reading

/// A text component read from JSON or NBT, as far as Cubit takes it apart.
enum Read {
    Simple(TextLine),
    Rich(String),
}

fn line_of(read: Read) -> (TextLine, bool) {
    match read {
        Read::Simple(line) => (line, false),
        Read::Rich(text) => (TextLine::plain(text), true),
    }
}

/// A text component in JSON (before 1.21.5): a string, an object or an
/// array, the first element the parent of the rest. Text that is not JSON
/// is read as plain text, as the game does.
fn read_json_text(s: &str) -> Read {
    match cubit_json::parse(s.as_bytes()) {
        Ok(json) => read_json(&json),
        Err(_) => Read::Simple(TextLine::plain(s)),
    }
}

fn read_json(json: &Json) -> Read {
    match json {
        Json::String(s) => Read::Simple(TextLine::plain(s.clone())),
        Json::Number(_) | Json::Bool(_) => Read::Simple(TextLine::plain(json.to_string())),
        Json::Array(items) => match items.as_slice() {
            [one] => read_json(one),
            _ => Read::Rich(items.iter().map(flat_json).collect()),
        },
        Json::Object(entries) => {
            let mut line = TextLine::plain(String::new());
            let mut simple = true;
            let mut extra: Option<&[Json]> = None;
            for (k, v) in entries {
                match (k.as_str(), v) {
                    ("text", Json::String(t)) => line.text.clone_from(t),
                    ("color", Json::String(c)) => line.color = Some(c.clone()),
                    ("bold", Json::Bool(b)) => line.bold = *b,
                    ("italic", Json::Bool(b)) => line.italic = *b,
                    ("type", Json::String(t)) if t == "text" => {}
                    ("extra", Json::Array(e)) => extra = Some(e),
                    _ => simple = false,
                }
            }
            // `{"text":"","extra":[X]}` is X, as the game's older files write a name.
            if let Some(extra) = extra {
                let unstyled = line.color.is_none() && !line.bold && line.italic;
                if simple
                    && unstyled
                    && line.text.is_empty()
                    && let [one] = extra
                {
                    return read_json(one);
                }
                if !extra.is_empty() {
                    return Read::Rich(flat_json(json));
                }
            }
            if simple { Read::Simple(line) } else { Read::Rich(flat_json(json)) }
        }
        Json::Null => Read::Rich(String::new()),
    }
}

/// The plain text of a JSON text component: its texts, a translated key as
/// the key, its children after it.
fn flat_json(json: &Json) -> String {
    match json {
        Json::String(s) => s.clone(),
        Json::Array(items) => items.iter().map(flat_json).collect(),
        Json::Object(_) => {
            let own = json
                .get("text")
                .and_then(Json::as_str)
                .or_else(|| json.get("translate").and_then(Json::as_str))
                .or_else(|| json.get("keybind").and_then(Json::as_str))
                .unwrap_or("");
            let children: String = json
                .get("extra")
                .and_then(Json::as_array)
                .map(|e| e.iter().map(flat_json).collect())
                .unwrap_or_default();
            format!("{own}{children}")
        }
        other => other.to_string(),
    }
}

fn byte_flag(t: &Tag) -> Option<bool> {
    match t {
        Tag::Byte(b) => Some(*b != 0),
        _ => None,
    }
}

/// A text component in NBT (1.21.5 on): a string, a compound, or a list.
fn read_nbt_text(tag: &Tag) -> Read {
    match tag {
        Tag::String(s) => Read::Simple(TextLine::plain(s.to_string_lossy().into_owned())),
        Tag::List(l) => match l.items() {
            [one] => read_nbt_text(one),
            items => Read::Rich(items.iter().map(flat_nbt).collect()),
        },
        Tag::Compound(c) => {
            // A list of mixed kinds keeps each non-compound element as `{"": value}`.
            if c.len() == 1
                && let Some(inner) = c.get("")
            {
                return read_nbt_text(inner);
            }
            let mut line = TextLine::plain(String::new());
            let mut simple = true;
            let mut extra: Option<&List> = None;
            for (k, v) in c.iter() {
                match (k.to_string_lossy().as_ref(), v) {
                    ("text", Tag::String(t)) => line.text = t.to_string_lossy().into_owned(),
                    ("color", Tag::String(t)) => line.color = Some(t.to_string_lossy().into_owned()),
                    ("bold", b) if byte_flag(b).is_some() => line.bold = byte_flag(b).unwrap_or(false),
                    ("italic", b) if byte_flag(b).is_some() => line.italic = byte_flag(b).unwrap_or(true),
                    ("type", Tag::String(t)) if t.to_string_lossy() == "text" => {}
                    ("extra", Tag::List(e)) => extra = Some(e),
                    _ => simple = false,
                }
            }
            if let Some(extra) = extra {
                let unstyled = line.color.is_none() && !line.bold && line.italic;
                if simple
                    && unstyled
                    && line.text.is_empty()
                    && let [one] = extra.items()
                {
                    return read_nbt_text(one);
                }
                if !extra.is_empty() {
                    return Read::Rich(flat_nbt(tag));
                }
            }
            if simple { Read::Simple(line) } else { Read::Rich(flat_nbt(tag)) }
        }
        other => Read::Simple(TextLine::plain(other.as_i64().map(|n| n.to_string()).unwrap_or_default())),
    }
}

fn flat_nbt(tag: &Tag) -> String {
    match tag {
        Tag::String(s) => s.to_string_lossy().into_owned(),
        Tag::List(l) => l.iter().map(flat_nbt).collect(),
        Tag::Compound(c) => {
            if let Some(inner) = c.get("")
                && c.len() == 1
            {
                return flat_nbt(inner);
            }
            let own = c
                .get_str("text")
                .or_else(|| c.get_str("translate"))
                .or_else(|| c.get_str("keybind"))
                .unwrap_or("");
            let children: String =
                c.get_list("extra").map(|e| e.iter().map(flat_nbt).collect()).unwrap_or_default();
            format!("{own}{children}")
        }
        other => other.as_i64().map(|n| n.to_string()).unwrap_or_default(),
    }
}

fn read_text(tag: &Tag, form: Form, plain_strings: bool) -> Read {
    match (form, tag) {
        (Form::Components { nbt: true }, t) => read_nbt_text(t),
        (_, Tag::String(s)) if plain_strings => {
            Read::Simple(TextLine::plain(s.to_string_lossy().into_owned()))
        }
        (_, Tag::String(s)) => read_json_text(&s.to_string_lossy()),
        (_, other) => Read::Rich(flat_nbt(other)),
    }
}

/// Reads what Cubit shows of a stack's extra data. `file_version` is the
/// data version of the file the stack is in.
pub fn read_details(stack: &Compound, file_version: i32) -> ItemDetails {
    let form = form_of(stack, file_version);
    let id = stack.get_str("id").unwrap_or("");
    let mut d = ItemDetails::default();
    let ench_key = enchantment_keys(id, form);
    match form {
        Form::Tag { json_lore } => {
            let Some(tag) = stack.get_compound("tag") else { return d };
            if let Some(display) = tag.get_compound("display") {
                if let Some(name) = display.get("Name") {
                    let (line, rich) = line_of(read_text(name, form, false));
                    d.name = Some(line);
                    d.name_rich = rich;
                }
                for line in display.get_list("Lore").map(List::items).unwrap_or_default() {
                    let (line, rich) = line_of(read_text(line, form, !json_lore));
                    d.lore.push(line);
                    d.lore_rich |= rich;
                }
                for (k, _) in display.iter() {
                    let k = k.to_string_lossy();
                    if k != "Name" && k != "Lore" {
                        d.other.push(format!("display.{k}"));
                    }
                }
            }
            for e in tag.get_list(ench_key).map(List::items).unwrap_or_default() {
                let Some(e) = e.as_compound() else { continue };
                if let (Some(eid), Some(lvl)) = (e.get_str("id"), e.get_i64("lvl")) {
                    d.enchantments.push((full_id(eid), clamp_i32(lvl)));
                }
            }
            d.damage = tag.get_i64("Damage").map(clamp_i32);
            d.unbreakable = tag.get("Unbreakable").and_then(byte_flag).unwrap_or(false);
            for (k, _) in tag.iter() {
                let k = k.to_string_lossy();
                if !matches!(k.as_ref(), "display" | "Damage" | "Unbreakable") && k != ench_key {
                    d.other.push(k.into_owned());
                }
            }
        }
        Form::Components { .. } => {
            let Some(c) = stack.get_compound("components") else { return d };
            if let Some(name) = c.get("minecraft:custom_name") {
                let (line, rich) = line_of(read_text(name, form, false));
                d.name = Some(line);
                d.name_rich = rich;
            }
            for line in c.get_list("minecraft:lore").map(List::items).unwrap_or_default() {
                let (line, rich) = line_of(read_text(line, form, false));
                d.lore.push(line);
                d.lore_rich |= rich;
            }
            if let Some(e) = c.get_compound(ench_key) {
                // `{levels: {...}}` before 1.21.5, the map itself since; read either.
                let levels = e.get_compound("levels").unwrap_or(e);
                for (k, v) in levels.iter() {
                    if let Some(lvl) = v.as_i64() {
                        d.enchantments.push((full_id(&k.to_string_lossy()), clamp_i32(lvl)));
                    }
                }
            }
            d.damage = c.get_i64("minecraft:damage").map(clamp_i32);
            d.max_damage = c.get_i64("minecraft:max_damage").map(clamp_i32);
            d.unbreakable = c.contains_key("minecraft:unbreakable");
            for (k, _) in c.iter() {
                let k = k.to_string_lossy();
                let mine = matches!(
                    k.as_ref(),
                    "minecraft:custom_name" | "minecraft:lore" | "minecraft:damage" | "minecraft:unbreakable"
                );
                if !mine && k != ench_key {
                    d.other.push(k.into_owned());
                }
            }
        }
    }
    d
}

fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

fn clamp_i32(n: i64) -> i32 {
    i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX })
}

// ----- Writing

fn check_text(line: &TextLine, what: &str, world_version: i32) -> Result<()> {
    if let Some(c) = &line.color {
        let hex = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit());
        if hex && world_version < HEX_COLOUR_FORM {
            return Err(data_error(format!(
                "{what}: colours by #rrggbb came with 1.16; this world is older"
            )));
        }
        if !hex && !COLOUR_NAMES.contains(&c.as_str()) {
            return Err(data_error(format!("{what}: {c} is not a colour the game knows")));
        }
    }
    if line.text.chars().any(|c| c == '\n' || c == '\r') {
        return Err(data_error(format!("{what} is one line")));
    }
    Ok(())
}

/// The text as JSON, as the game writes it: `{"text":"..."}` with the style
/// that differs from the game's own (italic only when turned off).
fn json_text(line: &TextLine) -> String {
    let mut o = vec![("text".to_owned(), Json::String(line.text.clone()))];
    if let Some(c) = &line.color {
        o.push(("color".to_owned(), Json::String(c.clone())));
    }
    if line.bold {
        o.push(("bold".to_owned(), Json::Bool(true)));
    }
    if !line.italic {
        o.push(("italic".to_owned(), Json::Bool(false)));
    }
    Json::Object(o).to_string()
}

fn styled(line: &TextLine) -> bool {
    line.color.is_some() || line.bold || !line.italic
}

/// The text as NBT (1.21.5 on): a string when it is plain, else a compound.
fn nbt_text(line: &TextLine) -> Tag {
    if !styled(line) {
        return Tag::String(line.text.as_str().into());
    }
    let mut c = Compound::new();
    c.insert("text", Tag::String(line.text.as_str().into()));
    if let Some(col) = &line.color {
        c.insert("color", Tag::String(col.as_str().into()));
    }
    if line.bold {
        c.insert("bold", Tag::Byte(1));
    }
    if !line.italic {
        c.insert("italic", Tag::Byte(0));
    }
    Tag::Compound(c)
}

/// A text as the game keeps one outside items at `data_version`: JSON in
/// a string before 1.21.5, NBT text since (a custom name, a sign's line).
pub(crate) fn text_at(line: &TextLine, data_version: i32) -> Tag {
    if data_version >= NBT_TEXT_FORM { nbt_text(line) } else { Tag::String(json_text(line).as_str().into()) }
}

/// Reads a text kept as [`text_at`] keeps one; `true` with it when the
/// text has more than one style, which a [`TextLine`] cannot hold.
pub fn read_text_at(tag: &Tag, data_version: i32) -> (TextLine, bool) {
    let form = if data_version >= NBT_TEXT_FORM {
        Form::Components { nbt: true }
    } else {
        Form::Tag { json_lore: true }
    };
    line_of(read_text(tag, form, false))
}

/// Whether the game keeps the line as given: a colour it knows, one line.
pub(crate) fn check_line(line: &TextLine, what: &str, world_version: i32) -> Result<()> {
    check_text(line, what, world_version)
}

fn text_tag(line: &TextLine, form: Form) -> Tag {
    match form {
        Form::Components { nbt: true } => nbt_text(line),
        _ => Tag::String(json_text(line).as_str().into()),
    }
}

fn lore_list(lines: &[TextLine], form: Form) -> Result<Tag> {
    let items: Vec<Tag> = match form {
        // 1.13 keeps plain strings, without style.
        Form::Tag { json_lore: false } => lines.iter().map(|l| Tag::String(l.text.as_str().into())).collect(),
        // An NBT list holds one kind: when any line is styled, each is a compound.
        Form::Components { nbt: true } if lines.iter().any(styled) => lines
            .iter()
            .map(|l| {
                let mut c = Compound::new();
                c.insert("text", Tag::String(l.text.as_str().into()));
                if let Tag::Compound(s) = nbt_text(l) {
                    for (k, v) in s.iter() {
                        c.insert(k.clone(), v.clone());
                    }
                }
                Tag::Compound(c)
            })
            .collect(),
        _ => lines.iter().map(|l| text_tag(l, form)).collect(),
    };
    if items.is_empty() {
        return Ok(Tag::List(List::empty(TagKind::String)));
    }
    List::from_items(items).map(Tag::List).map_err(|e| data_error(e.to_string()))
}

/// The compound at `key`, made when missing.
fn compound_at<'c>(parent: &'c mut Compound, key: &str) -> Result<&'c mut Compound> {
    if !parent.contains_key(key) {
        parent.insert(key, Tag::Compound(Compound::new()));
    }
    match parent.get_mut(key) {
        Some(Tag::Compound(c)) => Ok(c),
        _ => Err(data_error(format!("the stack's {key} is not a compound"))),
    }
}

fn drop_if_empty(parent: &mut Compound, key: &str) {
    if parent.get_compound(key).is_some_and(Compound::is_empty) {
        parent.remove(key);
    }
}

/// Checks `edit` against the world's version (`world_version`): the item
/// takes damage, the enchantments are the version's, their levels from 1
/// to 255, none twice, the text one line in colours the game knows.
fn check(edit: &DetailsEdit, id: &str, own_max_damage: Option<i32>, world_version: i32) -> Result<()> {
    if let Some(Some(name)) = &edit.name {
        check_text(name, "the name", world_version)?;
    }
    if let Some(lore) = &edit.lore {
        if lore.len() > MAX_LORE_LINES {
            return Err(data_error(format!("the game keeps at most {MAX_LORE_LINES} lore lines")));
        }
        for (i, line) in lore.iter().enumerate() {
            check_text(line, &format!("lore line {}", i + 1), world_version)?;
        }
    }
    if let Some(list) = &edit.enchantments {
        for (i, (eid, level)) in list.iter().enumerate() {
            if cubit_registry::enchantment(world_version, eid).is_none() {
                return Err(data_error(format!("{eid} is not an enchantment of this world's version")));
            }
            if *level == 0 {
                return Err(data_error(format!(
                    "{eid} takes a level from 1 to {}",
                    cubit_registry::MAX_ENCHANTMENT_LEVEL
                )));
            }
            if list[..i].iter().any(|(other, _)| other == eid) {
                return Err(data_error(format!("{eid} is listed twice")));
            }
        }
    }
    if let Some(damage) = edit.damage {
        let item_max = cubit_registry::item(world_version, id).map_or(0, |i| i32::from(i.max_damage));
        let max = own_max_damage.unwrap_or(item_max);
        if max <= 0 {
            return Err(data_error(format!("{id} does not wear, so it takes no damage")));
        }
        if i64::from(damage) > i64::from(max) {
            return Err(data_error(format!("{id} takes damage from 0 to {max}, not {damage}")));
        }
    }
    Ok(())
}

/// Changes a stack's extra data as `edit` says, in the form the stack is
/// in, keeping everything else. `file_version` is the data version of the
/// file the stack is in, `world_version` the world's, which the checks use.
pub(crate) fn apply_details(
    stack: &mut Compound,
    edit: &DetailsEdit,
    file_version: i32,
    world_version: i32,
) -> Result<()> {
    let id = stack.get_str("id").ok_or_else(|| data_error("the stack has no item id"))?.to_owned();
    let form = form_of(stack, file_version);
    let own_max =
        stack.get_compound("components").and_then(|c| c.get_i64("minecraft:max_damage")).map(clamp_i32);
    check(edit, &id, own_max, world_version)?;
    let ench_key = enchantment_keys(&id, form);
    match form {
        Form::Tag { .. } => {
            let tag = compound_at(stack, "tag")?;
            if edit.name.is_some() || edit.lore.is_some() {
                let display = compound_at(tag, "display")?;
                match &edit.name {
                    Some(Some(name)) if !name.text.is_empty() => {
                        display.insert("Name", text_tag(name, form));
                    }
                    Some(_) => {
                        display.remove("Name");
                    }
                    None => {}
                }
                match &edit.lore {
                    Some(lore) if !lore.is_empty() => {
                        display.insert("Lore", lore_list(lore, form)?);
                    }
                    Some(_) => {
                        display.remove("Lore");
                    }
                    None => {}
                }
                drop_if_empty(tag, "display");
            }
            if let Some(list) = &edit.enchantments {
                if list.is_empty() {
                    tag.remove(ench_key);
                } else {
                    let items = list
                        .iter()
                        .map(|(eid, level)| {
                            let mut e = Compound::new();
                            e.insert("id", Tag::String(eid.as_str().into()));
                            e.insert("lvl", Tag::Short(i16::from(*level)));
                            Tag::Compound(e)
                        })
                        .collect();
                    tag.insert(
                        ench_key,
                        Tag::List(List::from_items(items).map_err(|e| data_error(e.to_string()))?),
                    );
                }
            }
            if let Some(damage) = edit.damage {
                // As the game writes it on every stack that wears, 0 included.
                tag.insert(
                    "Damage",
                    Tag::Int(i32::try_from(damage).map_err(|_| data_error("damage beyond an int"))?),
                );
            }
            match edit.unbreakable {
                Some(true) => {
                    tag.insert("Unbreakable", Tag::Byte(1));
                }
                Some(false) => {
                    tag.remove("Unbreakable");
                }
                None => {}
            }
            drop_if_empty(stack, "tag");
        }
        Form::Components { nbt } => {
            let c = compound_at(stack, "components")?;
            match &edit.name {
                Some(Some(name)) if !name.text.is_empty() => {
                    c.insert("minecraft:custom_name", text_tag(name, form));
                }
                Some(_) => {
                    c.remove("minecraft:custom_name");
                }
                None => {}
            }
            match &edit.lore {
                Some(lore) if !lore.is_empty() => {
                    c.insert("minecraft:lore", lore_list(lore, form)?);
                }
                Some(_) => {
                    c.remove("minecraft:lore");
                }
                None => {}
            }
            if let Some(list) = &edit.enchantments {
                let mut levels = Compound::new();
                for (eid, level) in list {
                    levels.insert(eid.as_str(), Tag::Int(i32::from(*level)));
                }
                if nbt {
                    if list.is_empty() {
                        c.remove(ench_key);
                    } else {
                        c.insert(ench_key, Tag::Compound(levels));
                    }
                } else {
                    // Before 1.21.5 the levels sit under `levels`, beside a show_in_tooltip the stack may have.
                    let kept_more = c
                        .get_compound(ench_key)
                        .is_some_and(|e| e.iter().any(|(k, _)| k.to_string_lossy() != "levels"));
                    if list.is_empty() && !kept_more {
                        c.remove(ench_key);
                    } else {
                        compound_at(c, ench_key)?.insert("levels", Tag::Compound(levels));
                    }
                }
            }
            if let Some(damage) = edit.damage {
                // The game leaves damage 0 out.
                if damage == 0 {
                    c.remove("minecraft:damage");
                } else {
                    c.insert(
                        "minecraft:damage",
                        Tag::Int(i32::try_from(damage).map_err(|_| data_error("damage beyond an int"))?),
                    );
                }
            }
            match edit.unbreakable {
                Some(true) if !c.contains_key("minecraft:unbreakable") => {
                    c.insert("minecraft:unbreakable", Tag::Compound(Compound::new()));
                }
                Some(false) => {
                    c.remove("minecraft:unbreakable");
                }
                _ => {}
            }
            drop_if_empty(stack, "components");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(id: &str, form: &str) -> Compound {
        let mut s = Compound::new();
        s.insert("id", Tag::String(id.into()));
        if form == "tag" {
            s.insert("Count", Tag::Byte(1));
        } else {
            s.insert("count", Tag::Int(1));
        }
        s
    }

    fn styled_name() -> TextLine {
        TextLine { text: "Cubit's \"Blade\"".into(), color: Some("gold".into()), bold: true, italic: false }
    }

    fn edit() -> DetailsEdit {
        DetailsEdit {
            name: Some(Some(styled_name())),
            lore: Some(vec![TextLine::plain("Made in Cubit"), TextLine::plain("Second line")]),
            enchantments: Some(vec![("minecraft:sharpness".into(), 5), ("minecraft:unbreaking".into(), 3)]),
            damage: Some(100),
            unbreakable: Some(true),
        }
    }

    /// Each form writes what the game writes, and reads back what was written.
    #[test]
    fn each_form_round_trips() {
        for (form, file_version) in
            [("tag", 1631), ("tag", 3700), ("components", 3839), ("components", 4325), ("components", 5023)]
        {
            let mut s = stack("minecraft:diamond_sword", form);
            apply_details(&mut s, &edit(), file_version, file_version).unwrap();
            let d = read_details(&s, file_version);
            assert_eq!(d.name, Some(styled_name()), "{file_version}");
            assert!(!d.name_rich && !d.lore_rich, "{file_version}");
            assert_eq!(
                d.lore.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
                ["Made in Cubit", "Second line"]
            );
            assert_eq!(
                d.enchantments,
                [("minecraft:sharpness".into(), 5), ("minecraft:unbreaking".into(), 3)]
            );
            assert_eq!((d.damage, d.unbreakable), (Some(100), true), "{file_version}");
            assert!(d.other.is_empty(), "{file_version}: {:?}", d.other);
        }
    }

    #[test]
    fn forms_are_the_games() {
        // Before 1.20.5: tag, JSON text, lvl as a short.
        let mut s = stack("minecraft:diamond_sword", "tag");
        apply_details(&mut s, &edit(), 3700, 3700).unwrap();
        let tag = s.get_compound("tag").unwrap();
        assert_eq!(
            tag.get_compound("display").unwrap().get_str("Name"),
            Some(r#"{"text":"Cubit's \"Blade\"","color":"gold","bold":true,"italic":false}"#)
        );
        assert_eq!(
            tag.get_compound("display").unwrap().get_list("Lore").unwrap().items()[0].as_str(),
            Some(r#"{"text":"Made in Cubit"}"#)
        );
        let first = tag.get_list("Enchantments").unwrap().items()[0].as_compound().unwrap().clone();
        assert!(matches!(first.get("lvl"), Some(Tag::Short(5))));
        assert!(
            matches!(tag.get("Damage"), Some(Tag::Int(100)))
                && matches!(tag.get("Unbreakable"), Some(Tag::Byte(1)))
        );
        // 1.13: lore as plain strings.
        let mut s = stack("minecraft:diamond_sword", "tag");
        apply_details(&mut s, &edit(), 1631, 1631).unwrap();
        let lore =
            s.get_compound("tag").unwrap().get_compound("display").unwrap().get_list("Lore").unwrap().clone();
        assert_eq!(lore.items()[0].as_str(), Some("Made in Cubit"));
        // 1.20.5 to 1.21.4: components, JSON in strings, levels under `levels`.
        let mut s = stack("minecraft:diamond_sword", "components");
        apply_details(&mut s, &edit(), 3839, 3839).unwrap();
        let c = s.get_compound("components").unwrap();
        assert!(c.get_str("minecraft:custom_name").unwrap().starts_with(r#"{"text":"#));
        assert!(matches!(
            c.get_compound("minecraft:enchantments")
                .unwrap()
                .get_compound("levels")
                .unwrap()
                .get("minecraft:sharpness"),
            Some(Tag::Int(5))
        ));
        assert!(matches!(c.get("minecraft:unbreakable"), Some(Tag::Compound(u)) if u.is_empty()));
        // 1.21.5 on: NBT text, the levels map itself.
        let mut s = stack("minecraft:diamond_sword", "components");
        apply_details(&mut s, &edit(), 4325, 4325).unwrap();
        let c = s.get_compound("components").unwrap();
        let name = c.get_compound("minecraft:custom_name").unwrap();
        assert_eq!(name.get_str("color"), Some("gold"));
        assert!(
            matches!(name.get("bold"), Some(Tag::Byte(1)))
                && matches!(name.get("italic"), Some(Tag::Byte(0)))
        );
        assert_eq!(
            c.get_list("minecraft:lore").unwrap().items()[0].as_str(),
            Some("Made in Cubit"),
            "plain lore as strings"
        );
        assert!(matches!(
            c.get_compound("minecraft:enchantments").unwrap().get("minecraft:sharpness"),
            Some(Tag::Int(5))
        ));
    }

    #[test]
    fn books_hold_their_enchantments_to_give() {
        let only = DetailsEdit {
            enchantments: Some(vec![("minecraft:mending".into(), 1)]),
            ..DetailsEdit::default()
        };
        let mut s = stack(BOOK, "tag");
        apply_details(&mut s, &only, 3700, 3700).unwrap();
        assert!(s.get_compound("tag").unwrap().contains_key("StoredEnchantments"));
        let mut s = stack(BOOK, "components");
        apply_details(&mut s, &only, 5023, 5023).unwrap();
        assert!(s.get_compound("components").unwrap().contains_key("minecraft:stored_enchantments"));
        assert_eq!(read_details(&s, 5023).enchantments, [("minecraft:mending".into(), 1)]);
    }

    #[test]
    fn what_is_not_edited_is_kept() {
        let mut s = stack("minecraft:leather_chestplate", "tag");
        let mut tag = Compound::new();
        let mut display = Compound::new();
        display.insert("color", Tag::Int(0xFF0000));
        display.insert("Name", Tag::String(r#"[{"text":"Red ","color":"red"},{"text":"coat"}]"#.into()));
        tag.insert("display", Tag::Compound(display));
        tag.insert("RepairCost", Tag::Int(3));
        s.insert("tag", Tag::Compound(tag));
        let d = read_details(&s, 3700);
        assert!(d.name_rich, "two styles");
        assert_eq!(d.name.as_ref().unwrap().text, "Red coat");
        assert_eq!(d.other, ["display.color", "RepairCost"]);
        // Changing the damage keeps the name, with both its styles, and the rest.
        apply_details(&mut s, &DetailsEdit { damage: Some(5), ..DetailsEdit::default() }, 3700, 3700)
            .unwrap();
        let tag = s.get_compound("tag").unwrap();
        assert!(tag.get_compound("display").unwrap().get_str("Name").unwrap().contains("Red "));
        assert_eq!(tag.get_compound("display").unwrap().get_i64("color"), Some(0xFF0000));
        assert_eq!(tag.get_i64("RepairCost"), Some(3));
        // Taking everything away leaves no empty compounds behind.
        let mut s = stack("minecraft:diamond_sword", "components");
        apply_details(&mut s, &edit(), 4325, 4325).unwrap();
        let clear = DetailsEdit {
            name: Some(None),
            lore: Some(vec![]),
            enchantments: Some(vec![]),
            damage: Some(0),
            unbreakable: Some(false),
        };
        apply_details(&mut s, &clear, 4325, 4325).unwrap();
        assert!(!s.contains_key("components"), "{s:?}");
    }

    #[test]
    fn reads_the_forms_the_game_and_older_files_wrote() {
        let simple = |t: &str| match read_json_text(t) {
            Read::Simple(l) => Some(l),
            Read::Rich(_) => None,
        };
        assert_eq!(simple(r#""Plain""#).unwrap().text, "Plain");
        assert_eq!(simple(r#"{"text":"","extra":[{"text":"Old"}]}"#).unwrap().text, "Old");
        assert_eq!(simple("not json").unwrap().text, "not json");
        assert!(simple(r#"{"translate":"item.minecraft.stick"}"#).is_none());
        let rich = read_json_text(r#"{"text":"A","extra":[{"text":"B","bold":true}]}"#);
        assert!(matches!(rich, Read::Rich(t) if t == "AB"));
        // A list of mixed kinds since 1.21.5: `{"": "text"}`.
        let mut wrapped = Compound::new();
        wrapped.insert("", Tag::String("Wrapped".into()));
        assert!(matches!(read_nbt_text(&Tag::Compound(wrapped)), Read::Simple(l) if l.text == "Wrapped"));
    }

    #[test]
    fn refuses_what_the_game_would_not_keep() {
        let try_edit =
            |e: DetailsEdit, id: &str, v: i32| apply_details(&mut stack(id, "components"), &e, v, v);
        let ench = |list: Vec<(&str, u8)>| DetailsEdit {
            enchantments: Some(list.into_iter().map(|(i, l)| (i.to_owned(), l)).collect()),
            ..DetailsEdit::default()
        };
        assert!(try_edit(ench(vec![("minecraft:sharpness", 0)]), "minecraft:diamond_sword", 5023).is_err());
        assert!(try_edit(ench(vec![("minecraft:not_one", 1)]), "minecraft:diamond_sword", 5023).is_err());
        assert!(try_edit(ench(vec![("minecraft:density", 1)]), "minecraft:mace", 3337).is_err(), "1.21's");
        assert!(
            try_edit(
                ench(vec![("minecraft:sharpness", 1), ("minecraft:sharpness", 2)]),
                "minecraft:diamond_sword",
                5023
            )
            .is_err()
        );
        // Above the game's own maximum, as commands give them: kept.
        assert!(try_edit(ench(vec![("minecraft:sharpness", 255)]), "minecraft:diamond_sword", 5023).is_ok());
        let damage = |n| DetailsEdit { damage: Some(n), ..DetailsEdit::default() };
        assert!(try_edit(damage(1562), "minecraft:diamond_sword", 5023).is_err());
        assert!(try_edit(damage(1561), "minecraft:diamond_sword", 5023).is_ok());
        assert!(try_edit(damage(1), "minecraft:stone", 5023).is_err(), "stone does not wear");
        let name = |line: TextLine| DetailsEdit { name: Some(Some(line)), ..DetailsEdit::default() };
        let coloured = |c: &str| TextLine { color: Some(c.into()), ..TextLine::plain("x") };
        assert!(try_edit(name(coloured("pink")), "minecraft:stone", 5023).is_err());
        assert!(try_edit(name(coloured("#ff8800")), "minecraft:stone", 5023).is_ok());
        assert!(try_edit(name(coloured("#ff8800")), "minecraft:stone", 1976).is_err(), "before 1.16");
        assert!(try_edit(name(TextLine::plain("two\nlines")), "minecraft:stone", 5023).is_err());
    }
}
