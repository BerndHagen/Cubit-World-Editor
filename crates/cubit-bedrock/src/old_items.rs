//! An item stack of any Bedrock version as today's game has it.
//!
//! Like block states ([`crate::upgrade`]), the game rewrites a stack only
//! when it saves what holds it. Before 1.6 an item was a number; then a name
//! and a `Damage` value that was the kind of some items (`minecraft:dye` 4,
//! today `minecraft:lapis_lazuli`) and the wear of others; a block's item
//! has had its block state beside it (`Block`) since 1.9, which says what
//! `Damage` said before. Nothing says which version saved a stack, so every
//! version's changes are applied in turn, and a name of today passes
//! through them as it is.
//!
//! The data is the PocketMine team's BedrockItemUpgradeSchema (CC0 1.0),
//! written by `tools/registry/bedrock-upgrades.mjs`; the Bedrock server
//! judges what comes out (`tools/gate/bedrock-old-items.mjs`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_json::Json;
use cubit_nbt::{Compound, NamedTag, Tag};
use cubit_registry::bedrock as table;

use crate::upgrade;

const UPGRADES: &str = include_str!("../data/item-upgrades.json");
const NUMBERS: &str = include_str!("../data/item-numbers.txt");

/// What a version changed: names, and names for a kind told by `Damage`.
struct Version {
    renamed: HashMap<String, String>,
    kinds: HashMap<String, HashMap<i64, String>>,
}

fn versions() -> &'static [Version] {
    static V: OnceLock<Vec<Version>> = OnceLock::new();
    V.get_or_init(|| {
        let names = |j: Option<&Json>| -> Vec<(String, String)> {
            let entries = j.and_then(Json::as_object).unwrap_or_default();
            entries.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect()
        };
        UPGRADES
            .lines()
            .filter_map(|l| cubit_json::parse(l.as_bytes()).ok())
            .map(|s| Version {
                renamed: names(s.get("renamedIds")).into_iter().collect(),
                kinds: s
                    .get("remappedMetas")
                    .and_then(Json::as_object)
                    .unwrap_or_default()
                    .iter()
                    .map(|(item, kinds)| {
                        let kinds = names(Some(kinds)).into_iter();
                        (item.clone(), kinds.filter_map(|(k, v)| Some((k.parse().ok()?, v))).collect())
                    })
                    .collect(),
            })
            .collect()
    })
}

/// The name of an item by its number, as worlds of before 1.6 keep it.
#[must_use]
pub fn by_number(id: i64) -> Option<&'static str> {
    static N: OnceLock<HashMap<i64, &'static str>> = OnceLock::new();
    let numbers = NUMBERS.lines().filter_map(|l| l.split_once('\t'));
    N.get_or_init(|| numbers.filter_map(|(id, name)| Some((id.parse().ok()?, name))).collect())
        .get(&id)
        .copied()
}

/// Every item name with a number, for the gate that judges this.
pub fn every_name() -> impl Iterator<Item = &'static str> {
    NUMBERS.lines().filter_map(|l| l.split_once('\t').map(|(_, name)| name))
}

/// The kinds an item had, as the first version gave them names of their own;
/// none for an item of one kind.
pub fn kinds_of(name: &str) -> Vec<i64> {
    let first = versions().iter().find_map(|v| v.kinds.get(name));
    let mut all: Vec<i64> = first.map(|k| k.keys().copied().collect()).unwrap_or_default();
    all.sort_unstable();
    all
}

/// The name of the item a stored block state's item is today, where an
/// upgrade changed the block.
fn of_block(stored: &NamedTag) -> Option<String> {
    let name = |s: &NamedTag| s.tag.as_compound()?.get_str("name").map(str::to_owned);
    let now = name(&upgrade::state(stored))?;
    (name(stored)? != now && table::item(&now, 0).is_some()).then_some(now)
}

/// An item's name and `Damage` as today's game has them, from the name and
/// `Damage` of any version, and the block state stored beside them.
#[must_use]
pub fn identity(name: &str, damage: i64, block: Option<&Compound>) -> (String, i64) {
    if let Some(now) = block.and_then(|b| of_block(&NamedTag::new(Tag::Compound(b.clone())))) {
        return (now, 0);
    }
    // Bits a block had beside its kind, which its item could keep.
    let (mut name, mut damage) = match (name, damage) {
        ("minecraft:leaves", _) => (name.to_owned(), damage & 3),
        ("minecraft:sapling", _) => (name.to_owned(), damage & 7),
        ("minecraft:brown_mushroom_block" | "minecraft:red_mushroom_block", 10 | 15) => {
            return ("minecraft:mushroom_stem".to_owned(), 0);
        }
        _ => (name.to_owned(), damage),
    };
    for v in versions() {
        if let Some(kinds) = v.kinds.get(&name) {
            // A kind the item never had is its first one to the game.
            if let Some(new) = kinds.get(&damage).or_else(|| kinds.get(&0)) {
                name.clone_from(new);
            }
            damage = 0;
        } else if let Some(new) = v.renamed.get(&name) {
            name.clone_from(new);
        }
    }
    // A block that has an item of another name, such as `item.bed`, as an item.
    if let Some(block) = name.strip_prefix("minecraft:item.") {
        let own =
            if block == "reeds" { "minecraft:sugar_cane".to_owned() } else { format!("minecraft:{block}") };
        if table::item(&own, 0).is_some() {
            return (own, 0);
        }
    }
    (name, damage)
}

/// The stack as today's game has it; borrowed where it is so already.
#[must_use]
pub fn stack(stored: &Compound) -> Cow<'_, Compound> {
    let name = match stored.get_str("Name") {
        Some(n) => n,
        None => match stored.get_i64("id").and_then(by_number) {
            Some(n) if n != "minecraft:air" => n,
            _ => return Cow::Borrowed(stored),
        },
    };
    let damage = stored.get_i64("Damage").unwrap_or(0);
    let (now, mut kind) = identity(name, damage, stored.get_compound("Block"));
    // What wears kept its wear in `Damage` until it went into its tag.
    let wears = table::item(&now, kind).is_some_and(|i| i.max_damage > 0);
    let wear = if wears { std::mem::take(&mut kind) } else { 0 };
    if stored.get_str("Name") == Some(now.as_str()) && kind == damage {
        return Cow::Borrowed(stored);
    }
    let mut out = stored.clone();
    out.remove("id");
    out.insert("Name", Tag::String(now.as_str().into()));
    out.insert("Damage", Tag::Short(i16::try_from(kind).unwrap_or(0)));
    if let Some(block) = stored.get_compound("Block") {
        let state = NamedTag::new(Tag::Compound(block.clone()));
        out.insert("Block", upgrade::state(&state).into_owned().tag);
    }
    if wear != 0 {
        let mut tag = stored.get_compound("tag").cloned().unwrap_or_default();
        if tag.get("Damage").is_none() {
            tag.insert("Damage", Tag::Int(i32::try_from(wear).unwrap_or(0)));
        }
        out.insert("tag", Tag::Compound(tag));
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_come_to_todays_names() {
        let of = |name: &str, damage: i64| identity(name, damage, None);
        let is = |name: &str, damage: i64| (name.to_owned(), damage);
        assert_eq!(of("minecraft:wool", 14), is("minecraft:red_wool", 0));
        assert_eq!(of("minecraft:dye", 4), is("minecraft:lapis_lazuli", 0));
        assert_eq!(of("minecraft:bed", 14), is("minecraft:bed", 14));
        assert_eq!(of("minecraft:stone", 0), is("minecraft:stone", 0));
        assert_eq!(of("minecraft:red_wool", 0), is("minecraft:red_wool", 0));
        let sword = match cubit_nbt::snbt::parse("{id: 276s, Damage: 12s, Count: 1b}").unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        };
        let now = stack(&sword).into_owned();
        assert_eq!(now.get_str("Name"), Some("minecraft:diamond_sword"));
        assert_eq!(
            (now.get_i64("Damage"), now.get_compound("tag").unwrap().get_i64("Damage")),
            (Some(0), Some(12))
        );
    }

    /// No item of today is taken for an old one.
    #[test]
    fn todays_items_stay() {
        let mut changed = Vec::new();
        for i in table::items() {
            let Ok(Tag::Compound(c)) = cubit_nbt::snbt::parse(i.stack) else { panic!("{}", i.stack) };
            if let Cow::Owned(now) = stack(&c) {
                changed.push(format!("{} {} -> {:?}", i.id, i.variant, now.get_str("Name")));
            }
        }
        assert!(changed.is_empty(), "{}", changed.join("\n"));
    }
}
