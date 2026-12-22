//! Brings block entity data, entities and the items in them from the form
//! one game version stores them in to another's, for pasting a copy into a
//! world of another version.
//!
//! The game upgrades such data itself only in a chunk saved by an older
//! version; data pasted into a chunk of its own version is read as it is, so
//! Cubit must write it in that version's form. Upgrading follows the game's
//! own DataFixer, step by step, each step at the release that brought the
//! change; `tools/gate/datafix.mjs` checks the result against the game's
//! own upgrade of the same data. Downgrading, which the game never does,
//! reverses the steps where the older form can say the same; what it cannot
//! say is dropped and reported in [`Report::lost`].
//!
//! Steps, oldest first:
//! - 1.16: attribute names (`generic.maxHealth` to `minecraft:generic.max_health`), UUIDs as four ints.
//! - 1.20: sign text on two sides (`Text1`..`Text4` to `front_text` and `back_text`).
//! - 1.20.2: effects by name (`ActiveEffects` to `active_effects`).
//! - 1.20.3: `grass` became `short_grass` (with the other item renames, by release).
//! - 1.20.5: items carry components instead of a tag; banner block entities' patterns.
//! - 26.3 (data version 5002): signs written before are allowed operator features.
//! - Later steps: see [`steps`].

use std::collections::BTreeMap;

use cubit_nbt::{Compound, List, Tag, TagKind};

mod before;
mod gear;
mod held;
pub mod legacy;
mod living;
pub mod numeric;
pub mod old;
mod player;
mod steps;
mod text;

pub use player::player;
pub use steps::{V1_14, V1_16, V1_20, V1_20_5};

/// What converting data did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Items, block entities and entities whose data changed form.
    pub changed: usize,
    /// What the target version could not hold, by what it was, with how
    /// often: dropped when downgrading, kept as custom data when the game's
    /// upgrade of it is not known to Cubit.
    pub lost: BTreeMap<String, u64>,
}

impl Report {
    pub(crate) fn lose(&mut self, what: impl Into<String>) {
        *self.lost.entry(what.into()).or_default() += 1;
    }
}

/// The direction and range of a conversion.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub from: i32,
    pub to: i32,
}

impl Span {
    /// Whether going up crosses the release at data version `at`: the data
    /// is older than it and the target is not.
    pub fn up(self, at: i32) -> bool {
        self.from < at && at <= self.to
    }

    /// Whether going down crosses it.
    pub fn down(self, at: i32) -> bool {
        self.to < at && at <= self.from
    }
}

/// A text component of data version `from` in the form of `to`: JSON in a
/// string before 1.21.5, NBT since.
pub fn text(tag: &Tag, from: i32, to: i32) -> Tag {
    match (from >= steps::V1_21_5, to >= steps::V1_21_5) {
        (true, false) => text::to_json(tag),
        (false, true) => text::to_nbt(tag),
        _ => tag.clone(),
    }
}

/// Converts a block entity's data (with its `id`) from data version `from` to `to`.
pub fn block_entity(data: &mut Compound, from: i32, to: i32, report: &mut Report) {
    if from == to {
        return;
    }
    let before = data.clone();
    let span = Span { from, to };
    walk_compound(data, span, report);
    held::entities_inside(data, span, report);
    steps::block_entity(data, span, report);
    if *data != before {
        report.changed += 1;
    }
}

/// Converts an entity's data (with its `id`) from data version `from` to
/// `to`, its passengers with it.
pub fn entity(data: &mut Compound, from: i32, to: i32, report: &mut Report) {
    if from == to {
        return;
    }
    let before = data.clone();
    convert_entity(data, Span { from, to }, report);
    if *data != before {
        report.changed += 1;
    }
}

fn convert_entity(data: &mut Compound, span: Span, report: &mut Report) {
    if let Some(Tag::List(passengers)) = data.get("Passengers").cloned() {
        let items = passengers
            .iter()
            .map(|p| match p {
                Tag::Compound(c) => {
                    let mut c = c.clone();
                    convert_entity(&mut c, span, report);
                    Tag::Compound(c)
                }
                other => other.clone(),
            })
            .collect();
        data.insert("Passengers", list(items));
    }
    let passengers = data.remove("Passengers");
    walk_compound(data, span, report);
    if let Some(p) = passengers {
        data.insert("Passengers", p);
    }
    held::entities_inside(data, span, report);
    if let Some(Tag::Compound(held)) = data.get_mut("TileEntityData") {
        steps::block_entity(held, span, report);
    }
    steps::entity(data, span, report);
}

/// Converts one item stack.
pub fn item(item: &mut Compound, from: i32, to: i32, report: &mut Report) {
    if from != to {
        convert_item(item, Span { from, to }, report);
    }
}

/// Whether a compound is an item stack: an `id` with a count (`Count` before
/// 1.20.5, `count` since) or components. Block entities and entities have
/// an `id` but neither.
pub(crate) fn is_item(c: &Compound) -> bool {
    c.get_str("id").is_some()
        && (c.contains_key("Count") || c.contains_key("count") || c.contains_key("components"))
}

pub(crate) fn convert_item(item: &mut Compound, span: Span, report: &mut Report) {
    // Items inside it first (a shulker box's contents, a crossbow's arrows),
    // so each step below moves items that are already in the target's form.
    for key in ["tag", "components"] {
        if let Some(mut inner) = item.remove(key) {
            walk(&mut inner, span, report);
            item.insert(key, inner);
        }
    }
    // What a block or an entity made of it would keep: the part before 1.20.5, when it is a tag of
    // the item, and the part since, when it is a component.
    let split = steps::V1_20_5;
    let parts = [
        Span { from: span.from.min(split - 1), to: span.to.min(split - 1) },
        Span { from: span.from.max(split), to: span.to.max(split) },
    ];
    let (before, after) = if span.from < span.to { (parts[0], parts[1]) } else { (parts[1], parts[0]) };
    data_of_item(item, before, report);
    steps::item(item, span, report);
    data_of_item(item, after, report);
}

/// Converts the block entity and entity data an item carries, whose items are done.
fn data_of_item(item: &mut Compound, span: Span, report: &mut Report) {
    if span.from == span.to {
        return;
    }
    let id = item.get_str("id").unwrap_or_default().to_owned();
    for (holder, block, entity) in [
        ("tag", "BlockEntityTag", "EntityTag"),
        ("components", "minecraft:block_entity_data", "minecraft:entity_data"),
    ] {
        let Some(Tag::Compound(held)) = item.get_mut(holder) else { continue };
        if holder == "components" {
            held::entities_inside(held, span, report);
        }
        for (key, kind) in
            [(block, steps::block_entity_of(&id).map(str::to_owned)), (entity, steps::entity_of(&id))]
        {
            let Some(Tag::Compound(data)) = held.get_mut(key) else { continue };
            // The kind is the item's where the data does not say.
            if !data.contains_key("id")
                && let Some(kind) = &kind
            {
                data.insert("id", string(kind));
            }
            held::entities_inside(data, span, report);
            if key == block {
                steps::block_entity(data, span, report);
            } else {
                steps::entity(data, span, report);
            }
            // An older game's own items do not repeat their kind, and do not stack with one that does.
            if holder == "tag" && span.to < span.from && kind.as_deref() == data.get_str("id") {
                data.remove("id");
            }
        }
    }
}

/// Converts every item stack inside a tag.
pub(crate) fn walk(tag: &mut Tag, span: Span, report: &mut Report) {
    match tag {
        Tag::Compound(c) => {
            if is_item(c) {
                convert_item(c, span, report);
            } else {
                walk_compound(c, span, report);
            }
        }
        Tag::List(l) if l.kind() == TagKind::Compound || l.kind() == TagKind::List => {
            let items = l
                .iter()
                .map(|t| {
                    let mut t = t.clone();
                    walk(&mut t, span, report);
                    t
                })
                .collect();
            *l = List::from_items(items).unwrap_or_else(|_| l.clone());
        }
        _ => {}
    }
}

pub(crate) fn walk_compound(c: &mut Compound, span: Span, report: &mut Report) {
    let mut out = Compound::new();
    for (k, v) in c.iter() {
        let mut v = v.clone();
        walk(&mut v, span, report);
        out.insert(k.clone(), v);
    }
    *c = out;
}

/// A list of tags of one kind; an empty list of compounds when empty.
pub(crate) fn list(items: Vec<Tag>) -> Tag {
    if items.is_empty() {
        return Tag::List(List::empty(TagKind::Compound));
    }
    Tag::List(List::from_items(items).unwrap_or_else(|_| List::empty(TagKind::Compound)))
}

pub(crate) fn string(s: impl AsRef<str>) -> Tag {
    Tag::String(s.as_ref().into())
}

#[cfg(test)]
mod tests;
