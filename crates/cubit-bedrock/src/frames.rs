//! Item frames between the editions: an entity in Java, a block with a block
//! entity in Bedrock.
//!
//! In both a frame hangs in a block's place and faces away from the block
//! behind it, the ways counted the same. Bedrock keeps the item's turn in
//! degrees, eighths of a full turn as Java's 0 to 7; a map it draws turned
//! by a quarter for each eighth, as Java does (seen in worlds with walls of
//! maps: neighbours fit together only so). Bedrock has one frame to a block,
//! and only where nothing else stands.

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock::{FRAME, GLOW_FRAME};

use crate::convert::{bedrock_stack, java_stack};
use crate::text::{PLAIN, bedrock_text};

/// The ways a frame can face, by both games' number.
const FACINGS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
/// How far a frame's centre is behind its block's.
const BEHIND: f64 = 0.468_75;
const JAVA_FRAME: &str = "minecraft:item_frame";
const JAVA_GLOW_FRAME: &str = "minecraft:glow_item_frame";

/// Whether a Java entity is an item frame.
pub fn is_java_frame(entity: &Compound) -> bool {
    matches!(entity.get_str("id"), Some(JAVA_FRAME | JAVA_GLOW_FRAME))
}

/// Whether a block, as Cubit reads it, is a Bedrock item frame.
pub fn is_bedrock_frame(state: &BlockState) -> bool {
    matches!(state.name.as_str(), FRAME | GLOW_FRAME)
}

/// The block a Java frame (of the form of Java 26.4.1) hangs in; `None` where
/// it does not say.
pub fn place_of(j: &Compound) -> Option<[i32; 3]> {
    match j.get("block_pos") {
        Some(Tag::IntArray(p)) => p.as_slice().try_into().ok(),
        _ => None,
    }
}

/// A Java frame as the Bedrock block and its block entity.
pub fn bedrock_frame(j: &Compound, left_out: &mut Vec<String>) -> (BlockState, Compound) {
    let glow = j.get_str("id") == Some(JAVA_GLOW_FRAME);
    let facing = j.get_i64("Facing").and_then(|f| FACINGS.get(usize::try_from(f).ok()?)).unwrap_or(&"south");
    let item = j.get_compound("Item").and_then(|i| bedrock_stack(i, left_out));
    let map = item.as_ref().and_then(|i| i.get_str("Name")) == Some("minecraft:filled_map");
    let mut b = Compound::new();
    if let Some(name) = j.get("CustomName") {
        b.insert("CustomName", Tag::String(bedrock_text(name, PLAIN).0.as_str().into()));
    }
    if let Some(item) = item {
        let chance = match j.get("ItemDropChance") {
            Some(Tag::Float(f)) => *f,
            _ => 1.0,
        };
        let turn = i16::try_from(j.get_i64("ItemRotation").unwrap_or(0).rem_euclid(8)).unwrap_or(0);
        b.insert("Item", Tag::Compound(item));
        b.insert("ItemDropChance", Tag::Float(chance));
        b.insert("ItemRotation", Tag::Float(f32::from(turn * 45)));
    }
    b.insert("id", Tag::String(if glow { "GlowItemFrame" } else { "ItemFrame" }.into()));
    b.insert("isMovable", Tag::Byte(1));
    for (key, what) in [("Invisible", "that it is invisible"), ("Fixed", "that it is fixed")] {
        if j.get_i64(key).is_some_and(|n| n != 0) {
            left_out.push(format!("of an item frame, {what}"));
        }
    }
    let mut state = BlockState::new(if glow { GLOW_FRAME } else { FRAME });
    state.properties = [("facing", *facing), ("map", if map { "true" } else { "false" }), ("photo", "false")]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into();
    (state, b)
}

/// A Bedrock frame at `at`, as its block is read and with its block entity
/// where it has one, as the Java entity (of the form of Java 26.4.1), which
/// has no `UUID` yet.
pub fn java_frame(
    state: &BlockState,
    b: Option<&Compound>,
    at: [i32; 3],
    left_out: &mut Vec<String>,
) -> Compound {
    let facing = FACINGS.iter().position(|f| state.property("facing") == Some(f)).unwrap_or(3);
    let mut pos = at.map(|v| f64::from(v) + 0.5);
    let (axis, sign) = [(1, -1.0), (1, 1.0), (2, -1.0), (2, 1.0), (0, -1.0), (0, 1.0)][facing];
    pos[axis] -= sign * BEHIND;
    let rotation =
        [[0.0, 90.0], [0.0, -90.0], [180.0, 0.0], [0.0, 0.0], [90.0, 0.0], [270.0, 0.0f32]][facing];
    let mut j = Compound::new();
    j.insert("id", Tag::String(if state.name == GLOW_FRAME { JAVA_GLOW_FRAME } else { JAVA_FRAME }.into()));
    j.insert("Pos", list(pos.map(Tag::Double).into(), TagKind::Double));
    j.insert("Motion", list([0.0; 3].map(Tag::Double).into(), TagKind::Double));
    j.insert("Rotation", list(rotation.map(Tag::Float).into(), TagKind::Float));
    j.insert("block_pos", Tag::IntArray(at.to_vec()));
    j.insert("Facing", Tag::Byte(i8::try_from(facing).unwrap_or(3)));
    j.insert("Invisible", Tag::Byte(0));
    j.insert("Fixed", Tag::Byte(0));
    let Some(b) = b else { return j };
    if let Some(name) = b.get_str("CustomName").filter(|n| !n.is_empty()) {
        j.insert("CustomName", Tag::String(name.into()));
    }
    let item = b.get_compound("Item").filter(|i| i.get_i64("Count").unwrap_or(0) > 0);
    if let Some(item) = item.and_then(|i| java_stack(i, left_out)) {
        let chance = match b.get("ItemDropChance") {
            Some(Tag::Float(f)) => *f,
            _ => 1.0,
        };
        let turn = match b.get("ItemRotation") {
            Some(Tag::Float(degrees)) => (0..8i8)
                .min_by(|x, y| {
                    let off = |n: &i8| (degrees.rem_euclid(360.0) - f32::from(*n) * 45.0).abs();
                    off(x).total_cmp(&off(y))
                })
                .unwrap_or(0),
            // Early versions kept the eighths themselves.
            Some(n) => i8::try_from(n.as_i64().unwrap_or(0).rem_euclid(8)).unwrap_or(0),
            None => 0,
        };
        j.insert("Item", Tag::Compound(item));
        j.insert("ItemRotation", Tag::Byte(turn));
        j.insert("ItemDropChance", Tag::Float(chance));
    }
    j
}

fn list(items: Vec<Tag>, kind: TagKind) -> Tag {
    Tag::List(List::from_items(items).unwrap_or(List::empty(kind)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(t: &str) -> Compound {
        match cubit_nbt::snbt::parse(t).unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_frame_goes_to_bedrock_and_back() {
        let mut lost = Vec::new();
        for facing in 0..6i64 {
            let j = snbt(&format!(
                r#"{{id: "minecraft:glow_item_frame", block_pos: [I; -5, 70, 9], Facing: {facing}b, ItemRotation: 3b, ItemDropChance: 1.0f, Item: {{id: "minecraft:clock", count: 1}}}}"#
            ));
            let (state, b) = bedrock_frame(&j, &mut lost);
            assert_eq!((state.name.as_str(), b.get_str("id")), (GLOW_FRAME, Some("GlowItemFrame")));
            assert_eq!(b.get("ItemRotation"), Some(&Tag::Float(135.0)));
            // As the game stores the block, and read again.
            let stored = cubit_registry::bedrock::bedrock_state(&state).unwrap();
            let props: Vec<(String, String)> = stored
                .properties
                .iter()
                .map(|(k, v)| {
                    let v = match v {
                        cubit_registry::bedrock::Value::Byte(n) => n.to_string(),
                        cubit_registry::bedrock::Value::Int(n) => n.to_string(),
                        cubit_registry::bedrock::Value::String(s) => (*s).to_owned(),
                    };
                    ((*k).to_owned(), v)
                })
                .collect();
            assert_eq!(cubit_registry::bedrock::java_state(stored.name, &props).unwrap(), state);
            let back = java_frame(&state, Some(&b), [-5, 70, 9], &mut lost);
            for key in ["id", "block_pos", "Facing", "ItemRotation", "ItemDropChance", "Item"] {
                assert_eq!(back.get(key), j.get(key), "{key}");
            }
        }
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn a_map_is_marked_and_an_old_turn_is_read() {
        let mut lost = Vec::new();
        let j = snbt(
            r#"{id: "minecraft:item_frame", Facing: 2b, Invisible: 1b, Item: {id: "minecraft:filled_map", count: 1, components: {"minecraft:map_id": 3}}}"#,
        );
        let (state, _) = bedrock_frame(&j, &mut lost);
        assert_eq!(state.to_string(), "minecraft:frame[facing=north,map=true,photo=false]");
        assert_eq!(lost, ["of an item frame, that it is invisible"]);
        let b = snbt(r#"{Item: {Name: "minecraft:clock", Count: 1b, Damage: 0s}, ItemRotation: 5b}"#);
        assert_eq!(java_frame(&state, Some(&b), [0; 3], &mut lost).get_i64("ItemRotation"), Some(5));
        // Against the wall south of it.
        assert_eq!(
            java_frame(&state, None, [0; 3], &mut lost).get("Pos"),
            snbt("{p: [0.5d, 0.5d, 0.96875d]}").get("p")
        );
    }
}
