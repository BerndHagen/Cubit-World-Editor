//! A block entity of any Bedrock version as today's game has it.
//!
//! The game rewrites one when it saves its chunk, so a world holds them as
//! every version it was played in stored them: a sign with its text on
//! itself (before 1.19.80), in four lines before that; a head turned in
//! sixteenths; a flower pot's plant, a spawner's mob and every item by
//! number. [`today`] says what the game makes of each when it loads it
//! (`tools/gate/bedrock-old-items.mjs`); what the game works out or fills
//! with its defaults is left to it.

use std::borrow::Cow;

use cubit_nbt::{Compound, List, NamedTag, Tag};

use crate::{old_items, upgrade};

/// The colour of a sign's text that has none: black.
const BLACK: i32 = -16_777_216;

/// One side of a sign as it is stored today.
fn side(text: &str, colour: i32, lit: bool, hide: bool, keep: bool) -> Tag {
    let mut c = Compound::new();
    c.insert("FilteredText", Tag::String("".into()));
    c.insert("HideGlowOutline", Tag::Byte(i8::from(hide)));
    c.insert("IgnoreLighting", Tag::Byte(i8::from(lit)));
    c.insert("PersistFormatting", Tag::Byte(i8::from(keep)));
    c.insert("SignTextColor", Tag::Int(colour));
    c.insert("Text", Tag::String(text.into()));
    c.insert("TextOwner", Tag::String("".into()));
    Tag::Compound(c)
}

/// The text of a sign goes to its front side; its back was not there.
fn sign(c: &mut Compound) {
    let flag = |c: &Compound, key: &str| c.get_i64(key).map(|v| v != 0);
    let front = if let Some(text) = c.get_str("Text") {
        let colour = c.get_i64("SignTextColor").and_then(|v| i32::try_from(v).ok()).unwrap_or(BLACK);
        // Before this flag every sign's text was drawn lit, though it had no outline.
        let lit = flag(c, "IgnoreLighting").unwrap_or(true);
        let glows = flag(c, "TextIgnoreLegacyBugResolved") == Some(true);
        side(text, colour, lit, lit && !glows, false)
    } else {
        // Each line took its formatting anew.
        let lines = ["Text1", "Text2", "Text3", "Text4"].map(|k| c.get_str(k).unwrap_or_default().to_owned());
        side(&lines.join("\n\u{a7}r"), BLACK, false, false, true)
    };
    for key in [
        "Text1",
        "Text2",
        "Text3",
        "Text4",
        "Text",
        "SignTextColor",
        "IgnoreLighting",
        "TextOwner",
        "TextIgnoreLegacyBugResolved",
        "PersistFormatting",
        "HideGlowOutline",
        "FilteredText",
    ] {
        c.remove(key);
    }
    c.insert("FrontText", front);
    c.insert("BackText", side("", BLACK, false, false, true));
    c.insert("IsWaxed", Tag::Byte(0));
}

/// The entity type of a number, as a spawner kept it: that of the spawn egg of the kind.
fn mob(number: i64) -> Option<String> {
    let (egg, _) = old_items::identity("minecraft:spawn_egg", number & 0xff, None);
    egg.strip_suffix("_spawn_egg").map(str::to_owned)
}

/// The block entity as today's game has it; borrowed where it is so already.
#[must_use]
pub fn today(stored: &Compound) -> Cow<'_, Compound> {
    let mut out: Option<Compound> = None;
    let mut change = |key: &str, value: Tag, gone: &[&str]| {
        let c = out.get_or_insert_with(|| stored.clone());
        for g in gone {
            c.remove(g);
        }
        c.insert(key, value);
    };
    match stored.get_str("id").unwrap_or_default() {
        "Sign" if !stored.contains_key("FrontText") => {
            let mut c = stored.clone();
            sign(&mut c);
            return Cow::Owned(c);
        }
        "Skull" if !stored.contains_key("Rotation") => {
            if let Some(turn) = stored.get_i64("Rot") {
                #[allow(clippy::cast_possible_truncation)] // A sixteenth of a turn.
                let degrees = (turn & 15) as f32 * 22.5;
                change("Rotation", Tag::Float(degrees), &["Rot"]);
            }
        }
        "FlowerPot" => {
            let plant = if let Some(p) = stored.get_compound("PlantBlock") {
                Some(NamedTag::new(Tag::Compound(p.clone())))
            } else {
                let item = stored.get_i64("item").filter(|n| *n != 0).and_then(old_items::by_number);
                let kind = i16::try_from(stored.get_i64("mData").unwrap_or(0)).unwrap_or(0);
                item.map(|name| upgrade::with_metadata(name, kind))
            };
            if let Some(Cow::Owned(now)) = plant.as_ref().map(upgrade::state) {
                change("PlantBlock", now.tag, &["item", "mData"]);
            }
        }
        "MobSpawner" if !stored.contains_key("EntityIdentifier") => {
            if let Some(kind) = stored.get_i64("EntityId").and_then(mob) {
                change("EntityIdentifier", Tag::String(kind.as_str().into()), &["EntityId"]);
            }
        }
        _ => {}
    }
    // What it holds.
    for (key, v) in stored.iter() {
        let key = key.to_string_lossy();
        match v {
            Tag::List(items) if key == "Items" => {
                let now: Vec<Cow<'_, Compound>> =
                    items.iter().filter_map(Tag::as_compound).map(old_items::stack).collect();
                if now.iter().any(|s| matches!(s, Cow::Owned(_)))
                    && let Ok(list) =
                        List::from_items(now.into_iter().map(|s| Tag::Compound(s.into_owned())).collect())
                {
                    change(&key, Tag::List(list), &[]);
                }
            }
            Tag::Compound(item) if matches!(key.as_ref(), "Item" | "RecordItem" | "item" | "book") => {
                if let Cow::Owned(now) = old_items::stack(item) {
                    change(&key, Tag::Compound(now), &[]);
                }
            }
            _ => {}
        }
    }
    out.map_or(Cow::Borrowed(stored), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(s: &str) -> Compound {
        match cubit_nbt::snbt::parse(s) {
            Ok(Tag::Compound(c)) => today(&c).into_owned(),
            other => panic!("{s}: {other:?}"),
        }
    }

    #[test]
    fn old_forms_come_to_todays() {
        let sign = of(r#"{id:"Sign",Text1:"One",Text2:"Two",Text3:"",Text4:""}"#);
        let front = sign.get_compound("FrontText").unwrap();
        assert_eq!(front.get_str("Text"), Some("One\n\u{a7}rTwo\n\u{a7}r\n\u{a7}r"));
        assert!(sign.get("Text1").is_none());
        assert_eq!(
            of(r#"{id:"MobSpawner",EntityId:34}"#).get_str("EntityIdentifier"),
            Some("minecraft:skeleton")
        );
        let pot = of(r#"{id:"FlowerPot",item:38s,mData:1}"#);
        assert_eq!(pot.get_compound("PlantBlock").unwrap().get_str("name"), Some("minecraft:blue_orchid"));
        let now = cubit_nbt::snbt::parse(r#"{id:"Skull",Rotation:90.0f,SkullType:2b}"#).unwrap();
        assert!(matches!(today(now.as_compound().unwrap()), Cow::Borrowed(_)));
    }
}
