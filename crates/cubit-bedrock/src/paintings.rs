//! Paintings between the editions: an entity in both, centred on the wall it
//! covers.
//!
//! Bedrock names the pictures of its first releases as they were written
//! then (`SkullAndRoses`) and the later ones as Java does (`pond`), which way
//! one faces as Java counts it (`Direction`), and once more in an older
//! count (`Dir`, north and south the other way round). Both games put a
//! painting's centre in the middle of what it covers, 1/32 of a block off
//! the wall. All of this is from paintings a player hung on the game's server;
//! `tools/gate/convert-details.mjs` has every picture hang on each wall in
//! both games.

use cubit_nbt::{Compound, List, Tag, TagKind};

pub(crate) const JAVA_PAINTING: &str = "minecraft:painting";
const BEDROCK_PAINTING: &str = "minecraft:painting";

/// Each picture: Java's name, Bedrock's, and how many blocks wide and high.
const PICTURES: [(&str, &str, i32, i32); 47] = [
    ("alban", "Alban", 1, 1),
    ("aztec", "Aztec", 1, 1),
    ("aztec2", "Aztec2", 1, 1),
    ("backyard", "backyard", 3, 4),
    ("baroque", "baroque", 2, 2),
    ("bomb", "Bomb", 1, 1),
    ("bouquet", "bouquet", 3, 3),
    ("burning_skull", "BurningSkull", 4, 4),
    ("bust", "Bust", 2, 2),
    ("cavebird", "cavebird", 3, 3),
    ("changing", "changing", 4, 2),
    ("cotan", "cotan", 3, 3),
    ("courbet", "Courbet", 2, 1),
    ("creebet", "Creebet", 2, 1),
    ("dennis", "dennis", 3, 3),
    ("donkey_kong", "DonkeyKong", 4, 3),
    ("endboss", "endboss", 3, 3),
    ("fern", "fern", 3, 3),
    ("fighters", "Fighters", 4, 2),
    ("finding", "finding", 4, 2),
    ("graham", "Graham", 1, 2),
    ("humble", "humble", 2, 2),
    ("kebab", "Kebab", 1, 1),
    ("lowmist", "lowmist", 4, 2),
    ("match", "Match", 2, 2),
    ("meditative", "meditative", 1, 1),
    ("orb", "orb", 4, 4),
    ("owlemons", "owlemons", 3, 3),
    ("passage", "passage", 4, 2),
    ("pigscene", "Pigscene", 4, 4),
    ("plant", "Plant", 1, 1),
    ("pointer", "Pointer", 4, 4),
    ("pond", "pond", 3, 4),
    ("pool", "Pool", 2, 1),
    ("prairie_ride", "prairie_ride", 1, 2),
    ("sea", "Sea", 2, 1),
    ("skeleton", "Skeleton", 4, 3),
    ("skull_and_roses", "SkullAndRoses", 2, 2),
    ("stage", "Stage", 2, 2),
    ("sunflowers", "sunflowers", 3, 3),
    ("sunset", "Sunset", 2, 1),
    ("tides", "tides", 3, 3),
    ("unpacked", "unpacked", 4, 4),
    ("void", "Void", 2, 2),
    ("wanderer", "Wanderer", 1, 2),
    ("wasteland", "Wasteland", 1, 1),
    ("wither", "Wither", 2, 2),
];

/// Bedrock's older count of the ways, by Java's (south, west, north, east).
const DIR: [i8; 4] = [2, 1, 0, 3];
/// Each way as x and z, and the way to its left as one looks along it.
const WAYS: [[f64; 2]; 4] = [[0.0, 1.0], [-1.0, 0.0], [0.0, -1.0], [1.0, 0.0]];
const LEFT: [usize; 4] = [3, 0, 1, 2];
/// How far a painting's centre is behind that of the block it hangs in.
const BEHIND: f64 = 0.468_75;

fn floats(values: &[f32]) -> Tag {
    Tag::List(
        List::from_items(values.iter().map(|v| Tag::Float(*v)).collect())
            .unwrap_or(List::empty(TagKind::Float)),
    )
}

/// How far a painting's centre is from its block's, to its left and up.
fn off_centre(blocks: i32) -> f64 {
    if blocks % 2 == 0 { 0.5 } else { 0.0 }
}

/// A Java painting's Bedrock record and its rotation; `None` for a picture
/// Bedrock has not (named).
pub(crate) fn to_bedrock(j: &Compound, left_out: &mut Vec<String>) -> Option<(Compound, Tag)> {
    let variant = j.get_str("variant").unwrap_or("a data pack's own");
    let name = variant.strip_prefix("minecraft:").unwrap_or(variant);
    let Some((_, motif, ..)) = PICTURES.iter().find(|(java, ..)| *java == name) else {
        left_out.push(format!("painting {variant}, which Bedrock has not"));
        return None;
    };
    let facing = facing_of(j.get_i64("facing"));
    let mut b = Compound::new();
    b.insert("OwnerNew", Tag::Long(-1));
    b.insert("Motif", Tag::String((*motif).into()));
    b.insert("OnGround", Tag::Byte(1));
    b.insert("Sitting", Tag::Byte(0));
    b.insert("definitions", Tag::List(List::empty(TagKind::String)));
    b.insert("identifier", Tag::String(BEDROCK_PAINTING.into()));
    face(&mut b, facing);
    Some((b, floats(&[f32::from(DIR[facing]) * 90.0, 0.0])))
}

/// Gives the Java entity `j`, which has its place, the picture and the wall
/// of the Bedrock record `b`; `false` for a picture Java has not (named).
pub(crate) fn to_java(b: &Compound, j: &mut Compound, pos: [f64; 3], left_out: &mut Vec<String>) -> bool {
    let motif = b.get_str("Motif").unwrap_or_default();
    // Early versions wrote the later pictures' names their own way too.
    let Some((java, _, width, height)) = PICTURES.iter().find(|(_, m, ..)| m.eq_ignore_ascii_case(motif))
    else {
        left_out.push(format!("painting {motif}, which Java has not"));
        return false;
    };
    let facing = way(b);
    let (way, left) = (WAYS[facing], WAYS[LEFT[facing]]);
    let (aside, up) = (off_centre(*width), off_centre(*height));
    let centre =
        [pos[0] + way[0] * BEHIND - left[0] * aside, pos[1] - up, pos[2] + way[1] * BEHIND - left[1] * aside];
    #[allow(clippy::cast_possible_truncation)] // A place in the world.
    let block = centre.map(|v| v.floor() as i32);
    j.insert("variant", Tag::String(format!("minecraft:{java}").as_str().into()));
    j.insert("facing", Tag::Byte(i8::try_from(facing).unwrap_or(0)));
    j.insert("block_pos", Tag::IntArray(block.to_vec()));
    j.insert("Rotation", floats(&[[0.0, 90.0, 180.0, 270.0][facing], 0.0]));
    true
}

fn facing_of(n: Option<i64>) -> usize {
    n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n < 4).unwrap_or(0)
}

/// Which way the painting of a Bedrock record faces: 0 south, 1 west, 2
/// north, 3 east.
fn way(b: &Compound) -> usize {
    match b.get_i64("Direction") {
        Some(n) => facing_of(Some(n)),
        None => {
            let dir = b.get_i64("Dir");
            DIR.iter().position(|d| Some(i64::from(*d)) == dir).unwrap_or(0)
        }
    }
}

fn face(b: &mut Compound, facing: usize) {
    crate::players::put_sorted(b, "Dir", Tag::Byte(DIR[facing]));
    crate::players::put_sorted(b, "Direction", Tag::Byte(i8::try_from(facing).unwrap_or(0)));
}

/// Turns the painting of a carried Bedrock record as `turned` turns the
/// ways; nothing where it is none.
pub fn turn(b: &mut Compound, turned: impl Fn(&str) -> &'static str) {
    const NAMES: [&str; 4] = ["south", "west", "north", "east"];
    if crate::old_entities::identifier(b).as_deref() != Some(BEDROCK_PAINTING) {
        return;
    }
    let to = turned(NAMES[way(b)]);
    face(b, NAMES.iter().position(|n| *n == to).unwrap_or(0));
}
