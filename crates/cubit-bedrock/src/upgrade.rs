//! A block state as the newest Bedrock Cubit knows has it, whatever version
//! saved it.
//!
//! The game rewrites a chunk's block states only when it saves the chunk, so
//! a world holds them in the form of every version it was played in:
//! `minecraft:wool` with a colour, or before 1.13 with a metadata value
//! (`val`), where today's game has `minecraft:red_wool`. [`state`] brings
//! one into today's form as the game does when it loads it: a metadata value
//! by what 1.12 made of it, then each version's changes in turn, those of
//! the version that saved it and older ones left out. The same table tells
//! the block numbers of before 1.2.13 ([`by_number`]).
//!
//! The data is the PocketMine team's BedrockBlockUpgradeSchema (CC0 1.0),
//! written by `tools/registry/bedrock-upgrades.mjs`; the Bedrock server
//! judges what comes out (`tools/gate/bedrock-upgrade.mjs`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_json::Json;
use cubit_nbt::{Compound, NamedTag, Tag};

const UPGRADES: &str = include_str!("../data/upgrades.json");
const NUMBERS: &str = include_str!("../data/numbers.txt");
const METADATA: &str = include_str!("../data/metadata.txt");

/// 1.12, whose states a metadata value is first read as, as it writes its version.
const OF_METADATA: i32 = 0x010C_0001;

/// Properties and their values, as a state holds them.
type Props = Vec<(String, Tag)>;

/// A block name made of a property's value (`wool` with `color` red: `red_wool`).
struct Flatten {
    prefix: String,
    property: String,
    suffix: String,
    /// Values spelled otherwise in the name.
    spelled: HashMap<String, String>,
}

/// A whole state another takes the place of: where all of `old` is in it.
struct Remap {
    old: Props,
    name: Result<String, Flatten>,
    new: Props,
    copied: Vec<String>,
}

/// What a version changed of one block, by its name before.
#[derive(Default)]
struct Change {
    remaps: Vec<Remap>,
    renamed: Option<String>,
    added: Props,
    removed: Vec<String>,
    properties: HashMap<String, String>,
    /// For a property, its old and new values.
    values: HashMap<String, Vec<(Tag, Tag)>>,
    flattened: Option<Flatten>,
}

struct Version {
    number: i32,
    /// Whether the game made these changes without counting up: a state of
    /// the number may lack them. The first of a number came with it, so
    /// every state of the number has those.
    uncounted: bool,
    blocks: HashMap<String, Change>,
}

fn value(j: &Json) -> Option<Tag> {
    let (kind, v) = j.as_object()?.first()?;
    #[allow(clippy::cast_possible_truncation)] // Whole numbers of 32 bits.
    Some(match kind.as_str() {
        "byte" => Tag::Byte(v.as_f64()? as i8),
        "int" => Tag::Int(v.as_f64()? as i32),
        _ => Tag::String(v.as_str()?.into()),
    })
}

fn props(j: Option<&Json>) -> Props {
    let entries = j.and_then(Json::as_object).unwrap_or_default();
    entries.iter().filter_map(|(k, v)| Some((k.clone(), value(v)?))).collect()
}

fn words(j: Option<&Json>) -> Vec<String> {
    let items = j.and_then(Json::as_array).unwrap_or_default();
    items.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()
}

fn flatten(j: &Json) -> Option<Flatten> {
    let text = |k: &str| j.get(k).and_then(Json::as_str).map(str::to_owned);
    let spelled = j.get("flattenedValueRemaps").and_then(Json::as_object).unwrap_or_default();
    Some(Flatten {
        prefix: text("prefix")?,
        property: text("flattenedProperty")?,
        suffix: text("suffix")?,
        spelled: spelled.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect(),
    })
}

fn version(schema: &Json) -> Version {
    #[allow(clippy::cast_possible_truncation)] // Each part is a byte.
    let part = |k: &str| schema.get(k).and_then(Json::as_f64).unwrap_or(0.0) as i32;
    let number = part("maxVersionMajor") << 24
        | part("maxVersionMinor") << 16
        | part("maxVersionPatch") << 8
        | part("maxVersionRevision");
    let mut blocks: HashMap<String, Change> = HashMap::new();
    let section = |key: &str| schema.get(key).and_then(Json::as_object).unwrap_or_default();
    for (block, name) in section("renamedIds") {
        blocks.entry(block.clone()).or_default().renamed = name.as_str().map(str::to_owned);
    }
    for (block, list) in section("addedProperties") {
        blocks.entry(block.clone()).or_default().added = props(Some(list));
    }
    for (block, list) in section("removedProperties") {
        blocks.entry(block.clone()).or_default().removed = words(Some(list));
    }
    for (block, list) in section("renamedProperties") {
        blocks.entry(block.clone()).or_default().properties = list
            .as_object()
            .unwrap_or_default()
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect();
    }
    let index = schema.get("remappedPropertyValuesIndex");
    for (block, list) in section("remappedPropertyValues") {
        let of = |name: &Json| -> Vec<(Tag, Tag)> {
            let pairs = name.as_str().and_then(|n| index?.get(n)).and_then(Json::as_array);
            let pair = |p: &Json| Some((value(p.get("old")?)?, value(p.get("new")?)?));
            pairs.unwrap_or_default().iter().filter_map(pair).collect()
        };
        blocks.entry(block.clone()).or_default().values =
            list.as_object().unwrap_or_default().iter().map(|(k, v)| (k.clone(), of(v))).collect();
    }
    for (block, rule) in section("flattenedProperties") {
        blocks.entry(block.clone()).or_default().flattened = flatten(rule);
    }
    for (block, list) in section("remappedStates") {
        let remap = |r: &Json| {
            let name = match r.get("newName").and_then(Json::as_str) {
                Some(n) => Ok(n.to_owned()),
                None => Err(flatten(r.get("newFlattenedName")?)?),
            };
            Some(Remap {
                old: props(r.get("oldState")),
                name,
                new: props(r.get("newState")),
                copied: words(r.get("copiedState")),
            })
        };
        blocks.entry(block.clone()).or_default().remaps =
            list.as_array().unwrap_or_default().iter().filter_map(remap).collect();
    }
    Version { number, uncounted: false, blocks }
}

/// Every version's changes, oldest first.
fn versions() -> &'static [Version] {
    static V: OnceLock<Vec<Version>> = OnceLock::new();
    V.get_or_init(|| {
        let mut all: Vec<Version> = UPGRADES
            .lines()
            .filter_map(|l| cubit_json::parse(l.as_bytes()).ok())
            .map(|s| version(&s))
            .collect();
        for i in 1..all.len() {
            all[i].uncounted = all[i].number == all[i - 1].number;
        }
        all
    })
}

/// The states of 1.12 by name, each with its metadata.
fn metadata() -> &'static HashMap<&'static str, Vec<(i64, Props)>> {
    static M: OnceLock<HashMap<&'static str, Vec<(i64, Props)>>> = OnceLock::new();
    M.get_or_init(|| {
        let mut out = HashMap::new();
        for line in METADATA.lines() {
            let mut cells = line.split('\t');
            let Some(name) = cells.next() else { continue };
            let mut states: Vec<(i64, Props)> = Vec::new();
            for cell in cells {
                let Some(end) = cell.find([':', '=']) else { continue };
                let Ok(meta) = cell[..end].parse() else { continue };
                let rest = &cell[end + 1..];
                let state = if cell.as_bytes()[end] == b'=' {
                    states.iter().find(|s| Ok(s.0) == rest.parse()).map(|s| s.1.clone()).unwrap_or_default()
                } else {
                    rest.split(',').filter_map(property).collect()
                };
                states.push((meta, state));
            }
            out.insert(name, states);
        }
        out
    })
}

/// `key=b:1`, `key=i:3` or `key=s:text`.
fn property(text: &str) -> Option<(String, Tag)> {
    let (key, value) = text.split_once('=')?;
    let (kind, v) = value.split_once(':')?;
    let tag = match kind {
        "b" => Tag::Byte(v.parse().ok()?),
        "i" => Tag::Int(v.parse().ok()?),
        _ => Tag::String(v.into()),
    };
    Some((key.to_owned(), tag))
}

/// The name of a block by its number, as worlds of before 1.2.13 keep it.
#[must_use]
pub fn by_number(id: u8) -> Option<&'static str> {
    static N: OnceLock<Vec<Option<&'static str>>> = OnceLock::new();
    N.get_or_init(|| {
        let mut out = vec![None; 256];
        for (id, name) in NUMBERS.lines().filter_map(|l| l.split_once('\t')) {
            if let Some(slot) = id.parse::<usize>().ok().and_then(|id| out.get_mut(id)) {
                slot.get_or_insert(name);
            }
        }
        out
    })[usize::from(id)]
}

/// A state of before 1.13: a block's name and metadata value.
#[must_use]
pub fn with_metadata(name: &str, metadata: i16) -> NamedTag {
    let mut root = Compound::new();
    root.insert("name", Tag::String(name.into()));
    root.insert("val", Tag::Short(metadata));
    NamedTag::new(Tag::Compound(root))
}

/// Every block name and metadata value of 1.12.
pub fn with_every_metadata() -> impl Iterator<Item = (&'static str, i16)> {
    let mut all: Vec<_> = metadata()
        .iter()
        .flat_map(|(name, states)| states.iter().filter_map(|(m, _)| Some((*name, i16::try_from(*m).ok()?))))
        .collect();
    all.sort_unstable();
    all.into_iter()
}

fn find<'a>(props: &'a Props, key: &str) -> Option<&'a Tag> {
    props.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Puts `rule`'s name for a property's value; the property goes.
fn flattened(rule: &Flatten, props: &mut Props) -> Option<String> {
    let at = props.iter().position(|(k, _)| *k == rule.property)?;
    let value = match &props[at].1 {
        Tag::String(s) => s.to_string_lossy().into_owned(),
        other => other.as_i64()?.to_string(),
    };
    props.remove(at);
    let value = rule.spelled.get(&value).map_or(value.as_str(), String::as_str);
    Some(format!("{}{value}{}", rule.prefix, rule.suffix))
}

/// One version's changes to one state.
fn apply(change: &Change, name: &mut String, props: &mut Props) {
    for r in &change.remaps {
        if !r.old.iter().all(|(k, v)| find(props, k) == Some(v)) {
            continue;
        }
        let new_name = match &r.name {
            Ok(n) => n.clone(),
            Err(rule) => match flattened(rule, &mut props.clone()) {
                Some(n) => n,
                None => continue,
            },
        };
        let mut new = r.new.clone();
        new.extend(r.copied.iter().filter_map(|k| Some((k.clone(), find(props, k)?.clone()))));
        (*name, *props) = (new_name, new);
        return;
    }
    for key in &change.removed {
        props.retain(|(k, _)| k != key);
    }
    for (key, v) in props.iter_mut() {
        if let Some((_, new)) =
            change.values.get(key).and_then(|pairs| pairs.iter().find(|(old, _)| old == v))
        {
            *v = new.clone();
        }
        if let Some(new) = change.properties.get(key) {
            key.clone_from(new);
        }
    }
    for (key, v) in &change.added {
        if find(props, key).is_none() {
            props.push((key.clone(), v.clone()));
        }
    }
    if let Some(new) = &change.renamed {
        name.clone_from(new);
    }
    if let Some(new) = change.flattened.as_ref().and_then(|rule| flattened(rule, props)) {
        *name = new;
    }
}

/// The state as today's game has it; borrowed where it is so already.
#[must_use]
pub fn state(stored: &NamedTag) -> Cow<'_, NamedTag> {
    let Some(root) = stored.tag.as_compound() else { return Cow::Borrowed(stored) };
    let Some(name) = root.get_str("name") else { return Cow::Borrowed(stored) };
    let mut name = name.to_owned();
    let (mut props, saved_by): (Props, i32) = match root.get_compound("states") {
        Some(s) => (
            s.iter().map(|(k, v)| (k.to_string_lossy().into_owned(), v.clone())).collect(),
            root.get_i64("version").and_then(|v| i32::try_from(v).ok()).unwrap_or(0),
        ),
        None => {
            let meta = root.get_i64("val").unwrap_or(0);
            let Some(known) = metadata().get(name.as_str()) else { return Cow::Borrowed(stored) };
            let of = known.iter().find(|(m, _)| *m == meta).or(known.first());
            (of.map(|(_, s)| s.clone()).unwrap_or_default(), OF_METADATA)
        }
    };
    let before = (name.clone(), props.clone());
    for v in versions() {
        if saved_by > v.number || (saved_by == v.number && !v.uncounted) {
            continue;
        }
        if let Some(change) = v.blocks.get(&name) {
            apply(change, &mut name, &mut props);
        }
    }
    if root.get_compound("states").is_some() && before == (name.clone(), props.clone()) {
        return Cow::Borrowed(stored);
    }
    props.sort_by(|a, b| a.0.cmp(&b.0));
    let mut states = Compound::new();
    for (k, v) in props {
        states.insert(k.as_str(), v);
    }
    let mut out = Compound::new();
    out.insert("name", Tag::String(name.as_str().into()));
    out.insert("states", Tag::Compound(states));
    out.insert("version", Tag::Int(crate::edit::BLOCK_STATE_VERSION));
    Cow::Owned(NamedTag::new(Tag::Compound(out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sub_chunk::state_text;

    #[test]
    fn states_come_to_todays_form() {
        let of = |name: &str, meta: i16| state_text(&state(&with_metadata(name, meta)));
        assert_eq!(of("minecraft:wool", 14), "minecraft:red_wool");
        assert_eq!(of("minecraft:stone", 1), "minecraft:granite");
        assert_eq!(of("minecraft:log", 1), "minecraft:spruce_log[pillar_axis=y]");
        assert_eq!(by_number(35), Some("minecraft:wool"));
        // What today's game wrote stays itself.
        let now = NamedTag::new(
            cubit_nbt::snbt::parse(r#"{name:"minecraft:oak_log",states:{pillar_axis:"x"},version:18168865}"#)
                .unwrap(),
        );
        assert!(matches!(state(&now), Cow::Borrowed(_)));
    }

    /// Every block of 1.12 is one the tables of today's game name; a few of
    /// its states, such as a metadata value nothing uses, read as the nearest.
    /// Education Edition's blocks and those never in the game have no Java one.
    #[test]
    fn every_old_state_is_known_today() {
        let mut unknown: Vec<String> = Vec::new();
        for (name, meta) in with_every_metadata() {
            let now = state(&with_metadata(name, meta)).into_owned();
            let (id, _) = crate::java::stored_parts(&now);
            let name_only = id.trim_start_matches("minecraft:");
            let not_java = [
                "chemical_heat",
                "colored_torch_",
                "compound_creator",
                "deprecated_",
                "element_",
                "lab_table",
                "material_reducer",
                "hard_",
                "underwater_torch",
                "underwater_tnt",
                "glowingobsidian",
                "netherreactor",
                "reserved6",
                "info_update",
                "invisible_bedrock",
                "camera",
                "border_block",
                "allow",
                "deny",
                "frame",
                "moving_block",
                "stonecutter",
            ];
            if !cubit_registry::bedrock::is_known(&id) && !not_java.iter().any(|n| name_only.starts_with(n)) {
                unknown.push(format!("{name}:{meta} -> {}", state_text(&now)));
            }
        }
        assert!(unknown.is_empty(), "{} unknown:\n{}", unknown.len(), unknown.join("\n"));
    }
}
