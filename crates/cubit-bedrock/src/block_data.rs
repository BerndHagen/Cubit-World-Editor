//! What of a Java block state Bedrock keeps in the block's block entity,
//! not in its block state: a bed's and a banner's colour, a standing head's
//! rotation, which half of a double chest a chest is, a flower pot's plant,
//! a note block's note, a shulker box's facing, a copper golem statue's pose
//! and whether a piston is extended. (The Java states that do not come back
//! from Bedrock's block states alone; the rest of what they lose, such as a
//! floor button's facing or a mushroom block's faces, Bedrock keeps
//! nowhere, and a decorated pot's crack it does not have.)
//!
//! Both ways: [`block_entity`] gives the block entity a Java state is
//! written with, the game's own record for the block (as Bedrock 1.26.70
//! makes it when a block is placed, its keys in the order the game writes
//! them) or one carried along, with what the state decides set;
//! [`java_with_entity`] reads a Java state as its block entity says. What
//! each value means is what the game tells of it where it can be asked
//! (`tools/gate/bedrock-block-data.mjs`): a bed's colour and a banner's in
//! the name of the block's item, a pot's plant as that item, a double chest
//! by its 54 slots, a piston by its state. A head's rotation, a shulker
//! box's facing, a note and a statue's pose the game keeps as written but
//! does not tell; their meanings follow GeyserMC's translators, which
//! Bedrock clients are shown these blocks by.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

use crate::edit::BLOCK_STATE_VERSION;

/// The element kind of the empty lists the game writes in these records.
const EMPTY_LIST_KIND: TagKind = TagKind::End;

/// Java's dye colours, in the order of their numbers.
pub const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The kinds of block whose Java state Bedrock keeps partly in a block entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bed(u8),
    Banner(u8),
    Head,
    Chest,
    FlowerPot,
    NoteBlock,
    ShulkerBox,
    Statue,
    Piston { sticky: bool },
}

fn path(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn colour_of(name: &str, suffixes: &[&str]) -> Option<u8> {
    let p = path(name);
    suffixes.iter().find_map(|s| {
        let colour = p.strip_suffix(s)?;
        COLOURS.iter().position(|c| *c == colour).and_then(|i| u8::try_from(i).ok())
    })
}

fn kind(java: &str) -> Option<Kind> {
    let p = path(java);
    if let Some(c) = colour_of(java, &["_bed"]) {
        return Some(Kind::Bed(c));
    }
    if let Some(c) = colour_of(java, &["_banner", "_wall_banner"]) {
        return Some(Kind::Banner(c));
    }
    Some(match p {
        "skeleton_skull"
        | "wither_skeleton_skull"
        | "zombie_head"
        | "player_head"
        | "creeper_head"
        | "dragon_head"
        | "piglin_head" => Kind::Head,
        "chest" | "trapped_chest" => Kind::Chest,
        _ if p.ends_with("copper_chest") => Kind::Chest,
        "flower_pot" => Kind::FlowerPot,
        _ if p.starts_with("potted_") => Kind::FlowerPot,
        "note_block" => Kind::NoteBlock,
        _ if p == "shulker_box" || p.ends_with("_shulker_box") => Kind::ShulkerBox,
        _ if p.ends_with("copper_golem_statue") => Kind::Statue,
        "piston" => Kind::Piston { sticky: false },
        "sticky_piston" => Kind::Piston { sticky: true },
        _ => return None,
    })
}

/// The Java plant of each potted Java block (`minecraft:potted_poppy` holds
/// `minecraft:poppy`), and the other way round: the plant is the block named
/// after `potted_`, or for the bushes of azaleas, the azalea.
fn pots() -> &'static (HashMap<String, String>, HashMap<String, String>) {
    static TABLE: OnceLock<(HashMap<String, String>, HashMap<String, String>)> = OnceLock::new();
    TABLE.get_or_init(|| {
        let blocks = cubit_registry::blocks(table::JAVA_DATA_VERSION);
        let known = |n: &str| blocks.iter().any(|(b, _)| *b == n);
        let mut plant_of = HashMap::new();
        let mut pot_of = HashMap::new();
        for name in blocks.keys() {
            let Some(plant) = path(name).strip_prefix("potted_") else { continue };
            let plant = [plant.to_owned(), plant.strip_suffix("_bush").unwrap_or(plant).to_owned()]
                .into_iter()
                .map(|p| format!("minecraft:{p}"))
                .find(|p| known(p));
            if let Some(plant) = plant {
                plant_of.insert((*name).to_owned(), plant.clone());
                pot_of.insert(plant, (*name).to_owned());
            }
        }
        (plant_of, pot_of)
    })
}

/// A Bedrock block state as a block entity keeps one (a pot's plant):
/// `name`, `states`, `version`.
fn bedrock_state_tag(java: &BlockState) -> Option<Compound> {
    let state = table::bedrock_state(&cubit_registry::complete(java, table::JAVA_DATA_VERSION))?;
    let mut states = Compound::new();
    for (k, v) in &state.properties {
        states.insert(
            *k,
            match v {
                table::Value::Byte(b) => Tag::Byte(*b),
                table::Value::Int(i) => Tag::Int(*i),
                table::Value::String(s) => Tag::String((*s).into()),
            },
        );
    }
    let mut c = Compound::new();
    c.insert("name", Tag::String(state.name.into()));
    c.insert("states", Tag::Compound(states));
    c.insert("version", Tag::Int(BLOCK_STATE_VERSION));
    Some(c)
}

/// Java's horizontal directions, clockwise from north.
const AROUND: [&str; 4] = ["north", "east", "south", "west"];

fn turn(facing: &str, by: usize) -> Option<&'static str> {
    AROUND.iter().position(|d| *d == facing).map(|i| AROUND[(i + by) % 4])
}

fn step(at: [i32; 3], direction: &str) -> [i32; 3] {
    let [x, y, z] = at;
    match direction {
        "north" => [x, y, z - 1],
        "south" => [x, y, z + 1],
        "west" => [x - 1, y, z],
        "east" => [x + 1, y, z],
        _ => at,
    }
}

/// Where the other half of a double chest is: a left half's to the right of
/// its facing (clockwise), a right half's to its left. `None` for a single
/// chest.
pub fn chest_partner(java: &BlockState, at: [i32; 3]) -> Option<[i32; 3]> {
    if kind(&java.name) != Some(Kind::Chest) {
        return None;
    }
    let facing = java.property("facing")?;
    let side = match java.property("type")? {
        "left" => 1,
        "right" => 3,
        _ => return None,
    };
    Some(step(at, turn(facing, side)?))
}

/// Whether `other` is the other half `java`'s double chest needs: the same
/// chest, facing the same way, the other type.
pub fn completes_chest(java: &BlockState, other: &BlockState) -> bool {
    let opposite = match java.property("type") {
        Some("left") => "right",
        Some("right") => "left",
        _ => return false,
    };
    other.name == java.name
        && other.property("facing") == java.property("facing")
        && other.property("type") == Some(opposite)
}

/// Where the other part a block needs is, for Bedrock to keep it whole: a
/// double chest's other half ([`chest_partner`]), an extended piston's head
/// in front of it. `None` for a block that needs none.
pub fn other_part(java: &BlockState, at: [i32; 3]) -> Option<[i32; 3]> {
    match kind(&java.name)? {
        Kind::Chest => chest_partner(java, at),
        Kind::Piston { .. } if java.property("extended") == Some("true") => {
            let [x, y, z] = at;
            Some(match java.property("facing")? {
                "up" => [x, y + 1, z],
                "down" => [x, y - 1, z],
                facing => step(at, facing),
            })
        }
        _ => None,
    }
}

/// Whether a state may be the other part of some block ([`completes`]).
pub fn may_complete(state: &BlockState) -> bool {
    state.name == "minecraft:piston_head" || matches!(kind(&state.name), Some(Kind::Chest))
}

/// Whether `other` is the other part `java` needs ([`other_part`]): the
/// chest's other half, or the piston's head, facing the same way, sticky
/// for a sticky piston.
pub fn completes(java: &BlockState, other: &BlockState) -> bool {
    match kind(&java.name) {
        Some(Kind::Chest) => completes_chest(java, other),
        Some(Kind::Piston { sticky }) => {
            other.name == "minecraft:piston_head"
                && other.property("facing") == java.property("facing")
                && other.property("type") == Some(if sticky { "sticky" } else { "normal" })
        }
        _ => false,
    }
}

/// Java's six directions in the order of Bedrock's facing numbers.
const FACINGS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// Java's copper golem poses in the order of Bedrock's pose numbers.
const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];

/// The record the game makes for a block of `kind` when it is placed, as
/// Bedrock 1.26.70 writes it, without its position.
fn game_record(kind: Kind) -> Compound {
    let mut c = Compound::new();
    let empty_list = || Tag::List(List::empty(EMPTY_LIST_KIND));
    c.insert("BlockEntityVersion", Tag::Int(0));
    match kind {
        Kind::Bed(colour) => {
            c.insert("color", Tag::Byte(i8::try_from(colour).unwrap_or(0)));
            c.insert("id", Tag::String("Bed".into()));
        }
        Kind::Banner(colour) => {
            c.insert("Base", Tag::Int(15 - i32::from(colour)));
            c.insert("Type", Tag::Int(0));
            c.insert("id", Tag::String("Banner".into()));
        }
        Kind::Head => {
            c.insert("DoingAnimation", Tag::Byte(0));
            c.insert("MouthTickCount", Tag::Int(0));
            c.insert("Rotation", Tag::Float(0.0));
            c.insert("SkullType", Tag::Byte(-1));
            c.insert("id", Tag::String("Skull".into()));
        }
        Kind::Chest => {
            c.insert("Findable", Tag::Byte(0));
            c.insert("Items", empty_list());
            c.insert("id", Tag::String("Chest".into()));
        }
        Kind::FlowerPot => {
            c.insert("id", Tag::String("FlowerPot".into()));
        }
        Kind::NoteBlock => {
            c.insert("id", Tag::String("Music".into()));
            c.insert("note", Tag::Byte(0));
        }
        Kind::ShulkerBox => {
            c.insert("Findable", Tag::Byte(0));
            c.insert("Items", empty_list());
            c.insert("facing", Tag::Byte(1));
            c.insert("id", Tag::String("ShulkerBox".into()));
        }
        Kind::Statue => {
            let mut actor = Compound::new();
            actor.insert("ActorIdentifier", Tag::String("minecraft:copper_golem<>".into()));
            actor.insert("SaveData", Tag::Compound(Compound::new()));
            c.insert("Actor", Tag::Compound(actor));
            c.insert("Pose", Tag::Int(0));
            c.insert("id", Tag::String("CopperGolemStatue".into()));
        }
        Kind::Piston { sticky } => {
            c.insert("AttachedBlocks", empty_list());
            c.insert("BreakBlocks", empty_list());
            c.insert("LastProgress", Tag::Float(0.0));
            c.insert("NewState", Tag::Byte(0));
            c.insert("Progress", Tag::Float(0.0));
            c.insert("State", Tag::Byte(0));
            c.insert("Sticky", Tag::Byte(i8::from(sticky)));
            c.insert("id", Tag::String("PistonArm".into()));
            c.insert("isMovable", Tag::Byte(1));
        }
    }
    c
}

/// The keys in the game's order: by their bytes, as it writes them.
fn sorted(c: &Compound) -> Compound {
    let mut entries: Vec<_> = c.iter().collect();
    entries.sort_by_key(|(k, _)| k.to_string_lossy().into_owned());
    let mut out = Compound::new();
    for (k, v) in entries {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// The block entity Bedrock keeps for a Java state at `at`, where the state
/// decides some of it: `carried` (a block entity a copy or a move brought
/// along, keeping what else it holds, such as items or a banner's
/// patterns) or else the game's own record, with the state's part set, and
/// its position. A double chest is written as one where `whole`, that is
/// where its other half ([`other_part`]) is there too, and as a single
/// chest otherwise. `None` for a state that decides nothing kept there.
pub fn block_entity(
    java: &BlockState,
    at: [i32; 3],
    carried: Option<&Compound>,
    whole: bool,
) -> Option<Compound> {
    let kind = kind(&java.name)?;
    let same_block = carried.filter(|c| c.get_str("id") == game_record(kind).get_str("id"));
    let mut c = same_block.cloned().unwrap_or_else(|| game_record(kind));
    match kind {
        Kind::Bed(colour) => c.insert("color", Tag::Byte(i8::try_from(colour).unwrap_or(0))),
        Kind::Banner(colour) => c.insert("Base", Tag::Int(15 - i32::from(colour))),
        Kind::Head => {
            let rotation = java.property("rotation").and_then(|r| r.parse::<u8>().ok()).unwrap_or(0);
            c.insert("Rotation", Tag::Float(f32::from(rotation) * 22.5))
        }
        Kind::Chest => {
            for k in ["pairlead", "pairx", "pairz"] {
                c.remove(k);
            }
            if let Some([px, _, pz]) = chest_partner(java, at).filter(|_| whole) {
                // The game leads with the half placed first; the right half leads here, as GeyserMC writes it.
                c.insert("pairlead", Tag::Byte(i8::from(java.property("type") == Some("right"))));
                c.insert("pairx", Tag::Int(px));
                c.insert("pairz", Tag::Int(pz));
            }
            None
        }
        Kind::FlowerPot => {
            let plant = pots()
                .0
                .get(java.name.as_str())
                .and_then(|p| bedrock_state_tag(&BlockState::new(p.as_str())));
            match plant {
                Some(p) => c.insert("PlantBlock", Tag::Compound(p)),
                None => c.remove("PlantBlock"),
            }
        }
        Kind::NoteBlock => {
            let note = java.property("note").and_then(|n| n.parse::<i8>().ok()).unwrap_or(0);
            c.insert("note", Tag::Byte(note))
        }
        Kind::ShulkerBox => {
            let facing =
                java.property("facing").and_then(|f| FACINGS.iter().position(|d| *d == f)).unwrap_or(1);
            c.insert("facing", Tag::Byte(i8::try_from(facing).unwrap_or(1)))
        }
        Kind::Statue => {
            let pose = java
                .property("copper_golem_pose")
                .and_then(|p| POSES.iter().position(|d| *d == p))
                .unwrap_or(0);
            c.insert("Pose", Tag::Int(i32::try_from(pose).unwrap_or(0)))
        }
        Kind::Piston { sticky } => {
            // Extended only with its head in front: the game does away with a piston extended without one.
            let extended = java.property("extended") == Some("true") && whole;
            let (state, progress) = if extended { (2, 1.0) } else { (0, 0.0) };
            for (k, v) in [("State", Tag::Byte(state)), ("NewState", Tag::Byte(state))] {
                c.insert(k, v);
            }
            for k in ["Progress", "LastProgress"] {
                c.insert(k, Tag::Float(progress));
            }
            c.insert("Sticky", Tag::Byte(i8::from(sticky)))
        }
    };
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        c.insert(k, Tag::Int(v));
    }
    Some(if same_block.is_some() { c } else { sorted(&c) })
}

/// Every head was one block once, whose block entity said which: it reads as
/// a skeleton's.
fn old_head(java: BlockState, entity: &Compound) -> BlockState {
    let (stem, wall) = match path(&java.name) {
        "skeleton_skull" => ("skull", ""),
        "skeleton_wall_skull" => ("skull", "wall_"),
        _ => return java,
    };
    let name = match entity.get_i64("SkullType") {
        Some(1) => format!("minecraft:wither_skeleton_{wall}{stem}"),
        Some(2) => format!("minecraft:zombie_{wall}head"),
        Some(3) => format!("minecraft:player_{wall}head"),
        Some(4) => format!("minecraft:creeper_{wall}head"),
        Some(5) => format!("minecraft:dragon_{wall}head"),
        Some(6) => format!("minecraft:piglin_{wall}head"),
        _ => return java,
    };
    BlockState { name, properties: java.properties }
}

/// The piston heads sticky pistons hold out, by the pistons' block entities:
/// before 1.16 a head did not say it. Each direction a head may be in, and
/// the way it faces there.
pub(crate) fn sticky_heads(entities: &[([i32; 3], Compound)]) -> Vec<([i32; 3], &'static str)> {
    let out = |e: &Compound| {
        e.get_str("id") == Some("PistonArm")
            && e.get_i64("Sticky") == Some(1)
            && e.get_i64("State").is_some_and(|s| s != 0)
    };
    let steps = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
    let of = |p: [i32; 3]| {
        steps.into_iter().zip(FACINGS).map(move |(d, f)| ([p[0] + d[0], p[1] + d[1], p[2] + d[2]], f))
    };
    entities.iter().filter(|(_, e)| out(e)).flat_map(|(p, _)| of(*p)).collect()
}

/// A block as sticky where it is a piston's head that faces `facing`.
pub(crate) fn sticky_head(mut java: BlockState, facing: &str) -> BlockState {
    if java.name == "minecraft:piston_head" && java.property("facing") == Some(facing) {
        for (_, v) in java.properties.iter_mut().filter(|(k, _)| k == "type") {
            "sticky".clone_into(v);
        }
    }
    java
}

/// `java` (read from the block's Bedrock state) as its block entity says,
/// for the blocks whose Java state Bedrock keeps partly there; any other
/// state comes back as it is.
pub fn java_with_entity(java: BlockState, entity: &Compound, at: [i32; 3]) -> BlockState {
    let java = old_head(java, entity);
    let Some(kind) = kind(&java.name) else { return java };
    let int = |k: &str| entity.get(k).and_then(Tag::as_i64);
    let renamed = |java: BlockState, name: String| BlockState { name, properties: java.properties };
    let set = |mut java: BlockState, key: &str, value: &str| {
        if let Some(slot) = java.properties.iter_mut().find(|(k, _)| k == key) {
            value.clone_into(&mut slot.1);
        }
        java
    };
    match kind {
        Kind::Bed(_) => match int("color").and_then(|c| COLOURS.get(usize::try_from(c).ok()?)) {
            Some(c) => renamed(java, format!("minecraft:{c}_bed")),
            None => java,
        },
        Kind::Banner(_) => {
            let wall = path(&java.name).ends_with("_wall_banner");
            // A raid captain's banner is a type of its own, whatever colour it says.
            let base = if int("Type") == Some(1) { Some(15) } else { int("Base") };
            match base.and_then(|b| COLOURS.get(usize::try_from(15 - b).ok()?)) {
                Some(c) => renamed(java, format!("minecraft:{c}_{}banner", if wall { "wall_" } else { "" })),
                None => java,
            }
        }
        Kind::Head => match entity.get("Rotation") {
            Some(Tag::Float(r)) if java.property("rotation").is_some() => {
                #[allow(clippy::cast_possible_truncation)] // A sixteenth of a turn, 0 to 15.
                let rotation = ((r / 22.5).round() as i64).rem_euclid(16);
                set(java, "rotation", &rotation.to_string())
            }
            _ => java,
        },
        Kind::Chest => {
            let partner = int("pairx").zip(int("pairz"));
            let Some((px, pz)) = partner else { return set(java, "type", "single") };
            let mut left = set(java.clone(), "type", "left");
            let right = set(java, "type", "right");
            let p = [i32::try_from(px).unwrap_or(i32::MIN), at[1], i32::try_from(pz).unwrap_or(i32::MIN)];
            if chest_partner(&left, at) == Some(p) {
                left
            } else if chest_partner(&right, at) == Some(p) {
                right
            } else {
                left = set(left, "type", "single");
                left
            }
        }
        Kind::FlowerPot => {
            let Some(plant) = entity.get_compound("PlantBlock") else {
                return BlockState::new("minecraft:flower_pot");
            };
            let name = plant.get_str("name").unwrap_or_default();
            let props: Vec<(String, String)> = plant
                .get_compound("states")
                .map(|s| {
                    s.iter()
                        .map(|(k, v)| {
                            let v = match v {
                                Tag::String(s) => s.to_string_lossy().into_owned(),
                                other => other.as_i64().map_or_else(String::new, |n| n.to_string()),
                            };
                            (k.to_string_lossy().into_owned(), v)
                        })
                        .collect()
                })
                .unwrap_or_default();
            table::java_state(name, &props)
                .and_then(|p| pots().1.get(p.name.as_str()))
                .map_or(java, |pot| BlockState::new(pot.as_str()))
        }
        Kind::NoteBlock => match int("note") {
            Some(n) if (0..=24).contains(&n) => set(java, "note", &n.to_string()),
            _ => java,
        },
        Kind::ShulkerBox => match int("facing").and_then(|f| FACINGS.get(usize::try_from(f).ok()?)) {
            Some(f) => set(java, "facing", f),
            None => java,
        },
        Kind::Statue => match int("Pose").and_then(|p| POSES.get(usize::try_from(p).ok()?)) {
            Some(p) => set(java, "copper_golem_pose", p),
            None => java,
        },
        Kind::Piston { .. } => match int("State") {
            Some(s) => set(java, "extended", if s == 1 || s == 2 { "true" } else { "false" }),
            None => java,
        },
    }
}

/// Whether Bedrock keeps part of this Java block's state in its block entity.
pub fn keeps_state(java: &str) -> bool {
    kind(java).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str, props: &[(&str, &str)]) -> BlockState {
        let mut s = BlockState::new(name);
        for (k, v) in props {
            s.properties.push(((*k).into(), (*v).into()));
        }
        cubit_registry::complete(&s, table::JAVA_DATA_VERSION).into_owned()
    }

    #[test]
    fn an_old_head_is_the_one_its_block_entity_names() {
        let skull = |kind: i8, r: f32| {
            let mut e = Compound::new();
            e.insert("id", Tag::String("Skull".into()));
            e.insert("SkullType", Tag::Byte(kind));
            e.insert("Rotation", Tag::Float(r));
            e
        };
        let on_floor = state("minecraft:skeleton_skull", &[]);
        let creeper = java_with_entity(on_floor.clone(), &skull(4, 90.0), [0; 3]);
        assert_eq!(
            (creeper.name.as_str(), creeper.property("rotation")),
            ("minecraft:creeper_head", Some("4"))
        );
        let on_wall = state("minecraft:skeleton_wall_skull", &[("facing", "west")]);
        let wither = java_with_entity(on_wall.clone(), &skull(1, 0.0), [0; 3]);
        assert_eq!(
            (wither.name.as_str(), wither.property("facing")),
            ("minecraft:wither_skeleton_wall_skull", Some("west"))
        );
        // Today's blocks say it themselves.
        assert_eq!(java_with_entity(on_wall.clone(), &skull(-1, 0.0), [0; 3]), on_wall);
        let zombie = state("minecraft:zombie_head", &[]);
        assert_eq!(java_with_entity(zombie.clone(), &skull(4, 0.0), [0; 3]).name, zombie.name);
        for kind in 1..=6 {
            let name = java_with_entity(on_floor.clone(), &skull(kind, 0.0), [0; 3]).name;
            assert!(cubit_registry::knows(table::JAVA_DATA_VERSION, &name), "{name}");
        }
    }

    #[test]
    fn a_sticky_pistons_head_is_sticky_where_it_faces_away() {
        let mut e = Compound::new();
        e.insert("id", Tag::String("PistonArm".into()));
        e.insert("Sticky", Tag::Byte(1));
        e.insert("State", Tag::Byte(2));
        let heads = sticky_heads(&[([5, 64, 5], e)]);
        assert!(heads.contains(&([5, 63, 5], "down")) && heads.contains(&([6, 64, 5], "east")));
        let head = state("minecraft:piston_head", &[("facing", "east")]);
        assert_eq!(sticky_head(head.clone(), "east").property("type"), Some("sticky"));
        assert_eq!(sticky_head(head.clone(), "west"), head);
    }

    /// Each Java state of each block Bedrock keeps partly in a block entity
    /// comes back from the Bedrock state and the block entity it is written as.
    #[test]
    fn every_state_comes_back_from_its_bedrock_state_and_block_entity() {
        let mut checked = 0;
        for (name, info) in cubit_registry::blocks(table::JAVA_DATA_VERSION) {
            if !keeps_state(name) {
                continue;
            }
            let mut states = vec![Vec::<(String, String)>::new()];
            for (k, values) in &info.properties {
                states = states
                    .into_iter()
                    .flat_map(|s| {
                        values.iter().map(move |v| {
                            let mut t = s.clone();
                            t.push(((*k).to_owned(), (*v).to_owned()));
                            t
                        })
                    })
                    .collect();
            }
            for props in states {
                let mut java = BlockState::new(*name);
                java.properties = props;
                if java.property("waterlogged") == Some("true") || java.property("powered") == Some("true") {
                    continue;
                }
                let at = [10, 64, 10];
                let entity = block_entity(&java, at, None, true).unwrap();
                let bedrock = table::bedrock_state(&java).unwrap();
                let props: Vec<(String, String)> = bedrock
                    .properties
                    .iter()
                    .map(|(k, v)| {
                        let v = match v {
                            table::Value::Byte(b) => b.to_string(),
                            table::Value::Int(i) => i.to_string(),
                            table::Value::String(s) => (*s).to_owned(),
                        };
                        ((*k).to_owned(), v)
                    })
                    .collect();
                let read = table::java_state(bedrock.name, &props).unwrap();
                let back = java_with_entity(read, &entity, at);
                // The note block's instrument is the block below's, worked out by the game.
                let want = if path(name) == "note_block" {
                    set_prop(&java, "instrument", back.property("instrument").unwrap())
                } else {
                    java.clone()
                };
                assert_eq!(
                    *cubit_registry::complete(&back, table::JAVA_DATA_VERSION),
                    want,
                    "{java:?} via {entity:?}"
                );
                checked += 1;
            }
        }
        assert!(checked >= 1777, "{checked}");
    }

    fn set_prop(java: &BlockState, key: &str, value: &str) -> BlockState {
        let mut j = java.clone();
        for (k, v) in &mut j.properties {
            if k == key {
                value.clone_into(v);
            }
        }
        j
    }

    #[test]
    fn records_are_the_games_own() {
        let bed = block_entity(&state("minecraft:white_bed", &[]), [1, 2, 3], None, false).unwrap();
        assert_eq!(
            cubit_nbt::snbt::to_snbt(&Tag::Compound(bed)),
            "{BlockEntityVersion: 0, color: 0b, id: \"Bed\", x: 1, y: 2, z: 3}"
        );
        let banner = block_entity(&state("minecraft:white_banner", &[]), [0, 0, 0], None, false).unwrap();
        assert_eq!(banner.get_i64("Base"), Some(15));
        // A chest whose other half is not there is a single chest.
        let left = state("minecraft:chest", &[("type", "left"), ("facing", "north")]);
        assert!(block_entity(&left, [7, 0, 1], None, false).unwrap().get("pairx").is_none());
        let paired = block_entity(&left, [7, 0, 1], None, true).unwrap();
        assert_eq!(
            (paired.get_i64("pairx"), paired.get_i64("pairz"), paired.get_i64("pairlead")),
            (Some(8), Some(1), Some(0))
        );
        // A carried banner keeps its patterns; its colour is the state's.
        let mut carried = game_record(Kind::Banner(14));
        carried.insert("Patterns", Tag::List(List::empty(TagKind::Compound)));
        let moved =
            block_entity(&state("minecraft:blue_banner", &[]), [0, 0, 0], Some(&carried), false).unwrap();
        assert!(moved.get("Patterns").is_some());
        assert_eq!(moved.get_i64("Base"), Some(15 - 11));
        assert_eq!(
            pots().0.get("minecraft:potted_azalea_bush").map(String::as_str),
            Some("minecraft:azalea")
        );
        // An extended piston without its head is written retracted.
        let piston = state("minecraft:sticky_piston", &[("extended", "true"), ("facing", "south")]);
        assert_eq!(other_part(&piston, [0, 0, 0]), Some([0, 0, 1]));
        let head = state("minecraft:piston_head", &[("facing", "south"), ("type", "sticky")]);
        assert!(completes(&piston, &head));
        assert!(!completes(
            &piston,
            &state("minecraft:piston_head", &[("facing", "south"), ("type", "normal")])
        ));
        assert_eq!(block_entity(&piston, [0, 0, 0], None, false).unwrap().get_i64("State"), Some(0));
        assert_eq!(block_entity(&piston, [0, 0, 0], None, true).unwrap().get_i64("State"), Some(2));
    }
}
