//! Entities in a paste: a copied entity's data placed at its new position,
//! turned and mirrored with the blocks, as a new entity.
//!
//! What changes:
//!
//! - `Pos`, and `Motion` and the yaw in `Rotation`, turn with the blocks;
//! - hanging entities (item frames, paintings, leash knots) move their
//!   block (`TileX`/`TileY`/`TileZ`, or `block_pos`) and turn their facing
//!   (`Facing`/`facing`), keeping a painting's width on the side the game
//!   puts it, so that a mirrored painting covers the mirrored wall;
//! - every entity, passengers included, gets a new UUID (`UUID`, or before
//!   1.16 `UUIDMost`/`UUIDLeast`), and a leash to a copied entity follows it
//!   to its copy; a leash to a knot follows the knot;
//! - block positions some entities keep (an end crystal's beam target, a
//!   bee's hive and flower) move with the blocks.
//!
//! Other positions an entity remembers, such as a villager's bed and work
//! place, are kept as they were; the game finds new ones.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::transform::Transform;

/// The 3D direction order of an item frame's `Facing`.
const FACING_3D: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
/// The horizontal direction order of a painting's facing.
const FACING_2D: [&str; 4] = ["south", "west", "north", "east"];

/// Block positions some entities keep, as `{X, Y, Z}` or an int array.
const BLOCK_POSITIONS: [&str; 5] = ["BeamTarget", "HivePos", "hive_pos", "FlowerPos", "flower_pos"];

fn direction_vector(d: &str) -> [f64; 3] {
    match d {
        "north" => [0.0, 0.0, -1.0],
        "south" => [0.0, 0.0, 1.0],
        "west" => [-1.0, 0.0, 0.0],
        "east" => [1.0, 0.0, 0.0],
        "up" => [0.0, 1.0, 0.0],
        "down" => [0.0, -1.0, 0.0],
        _ => [0.0; 3],
    }
}

/// The horizontal direction counterclockwise of `d`, seen from above.
fn counterclockwise(d: &str) -> &'static str {
    match d {
        "north" => "west",
        "west" => "south",
        "south" => "east",
        "east" => "north",
        _ => "",
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The UUIDs of an entity and of every rider on it, added to `out`.
pub(crate) fn uuids_of(c: &Compound, out: &mut HashSet<u128>) {
    if let Some(u) = uuid_of(c) {
        out.insert(u);
    }
    for p in c.get_list("Passengers").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
        uuids_of(p, out);
    }
}

/// A UUID as stored: an int array since 1.16, two longs before.
pub(crate) fn uuid_of(c: &Compound) -> Option<u128> {
    match c.get("UUID") {
        Some(Tag::IntArray(v)) if v.len() == 4 => {
            Some(v.iter().fold(0u128, |acc, &w| (acc << 32) | u128::from(w.cast_unsigned())))
        }
        _ => match (c.get("UUIDMost"), c.get("UUIDLeast")) {
            (Some(Tag::Long(m)), Some(Tag::Long(l))) => {
                Some((u128::from(m.cast_unsigned()) << 64) | u128::from(l.cast_unsigned()))
            }
            _ => None,
        },
    }
}

fn set_uuid(c: &mut Compound, uuid: u128) {
    // Truncation is the point: the four 32-bit words and two 64-bit halves of the UUID.
    #[allow(clippy::cast_possible_truncation)]
    let word = |i: u32| ((uuid >> (96 - 32 * i)) as u32).cast_signed();
    #[allow(clippy::cast_possible_truncation)]
    let half = |high: bool| ((if high { uuid >> 64 } else { uuid }) as u64).cast_signed();
    if matches!(c.get("UUID"), Some(Tag::IntArray(_))) {
        c.insert("UUID", Tag::IntArray(vec![word(0), word(1), word(2), word(3)]));
    }
    if c.get("UUIDMost").is_some() {
        c.insert("UUIDMost", Tag::Long(half(true)));
        c.insert("UUIDLeast", Tag::Long(half(false)));
    }
}

/// Gives an entity a UUID in the form of version `data_version`.
pub(crate) fn give_uuid(c: &mut Compound, data_version: i32) {
    // 20w10a, before 1.16: one int array in place of two longs.
    const INT_ARRAY: i32 = 2504;
    if data_version >= INT_ARRAY {
        c.insert("UUID", Tag::IntArray(vec![0; 4]));
    } else {
        c.insert("UUIDMost", Tag::Long(0));
        c.insert("UUIDLeast", Tag::Long(0));
    }
    set_uuid(c, random_uuid());
}

/// A random version 4 UUID.
pub(crate) fn random_uuid() -> u128 {
    let mut out = 0u128;
    for _ in 0..2 {
        // Each RandomState is seeded afresh from the operating system.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(out);
        out = (out << 64) | u128::from(h.finish());
    }
    (out & !(0xF << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62)
}

fn doubles(c: &Compound, key: &str) -> Option<[f64; 3]> {
    let list = c.get_list(key)?;
    if list.len() != 3 {
        return None;
    }
    let mut out = [0.0; 3];
    for (slot, t) in out.iter_mut().zip(list.iter()) {
        *slot = match t {
            Tag::Double(v) => *v,
            Tag::Float(v) => f64::from(*v),
            _ => return None,
        };
    }
    Some(out)
}

fn set_doubles(c: &mut Compound, key: &str, v: [f64; 3]) {
    let items = v.iter().map(|&d| Tag::Double(d)).collect();
    if let Ok(list) = List::from_items(items) {
        c.insert(key, Tag::List(list));
    }
}

/// Places copied entities: new positions, facings and UUIDs.
#[derive(Debug)]
pub(crate) struct Placer {
    transform: Transform,
    size: [u32; 3],
    /// The copied box's lowest corner, where the copy's positions count from.
    origin: [i32; 3],
    /// The pasted box's lowest corner.
    at: [i32; 3],
    /// Each copied UUID and the one its copy gets.
    uuids: HashMap<u128, u128>,
}

impl Placer {
    /// A placer for `entities`, copied from a box at `origin` of `size`,
    /// pasted with its lowest corner at `at`.
    pub(crate) fn new<'a>(
        entities: impl IntoIterator<Item = &'a Compound>,
        transform: Transform,
        size: [u32; 3],
        origin: [i32; 3],
        at: [i32; 3],
    ) -> Self {
        let mut uuids = HashMap::new();
        fn collect(c: &Compound, uuids: &mut HashMap<u128, u128>) {
            if let Some(u) = uuid_of(c) {
                uuids.entry(u).or_insert_with(random_uuid);
            }
            for p in c.get_list("Passengers").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
                collect(p, uuids);
            }
        }
        for e in entities {
            collect(e, &mut uuids);
        }
        Self { transform, size, origin, at, uuids }
    }

    /// The same, but the entities whose UUID is in `keep` keep it: a
    /// restore puts back entities the world still holds there, replacing
    /// them, so nothing else in the world can have their UUIDs.
    pub(crate) fn keeping(mut self, keep: &HashSet<u128>) -> Self {
        for (old, new) in &mut self.uuids {
            if keep.contains(old) {
                *new = *old;
            }
        }
        self
    }

    /// A position in the copied box, in blocks with fractions, where it lands.
    pub(crate) fn point(&self, p: [f64; 3]) -> [f64; 3] {
        let local = [0, 1, 2].map(|i| p[i] - f64::from(self.origin[i]));
        let q = self.transform.point_in_box(local, self.size);
        [0, 1, 2].map(|i| q[i] + f64::from(self.at[i]))
    }

    /// A direction or speed, turned and mirrored; it has no position.
    fn vector(&self, v: [f64; 3]) -> [f64; 3] {
        let a = self.transform.point_in_box([0.0; 3], [0, 0, 0]);
        let b = self.transform.point_in_box(v, [0, 0, 0]);
        [b[0] - a[0], v[1], b[2] - a[2]]
    }

    fn cell(&self, b: [i32; 3]) -> [i32; 3] {
        let local = [0, 1, 2].map(|i| b[i] - self.origin[i]);
        let q = self.transform.in_box(local, self.size);
        [0, 1, 2].map(|i| q[i] + self.at[i])
    }

    /// The entity's data as pasted.
    pub(crate) fn place(&self, data: &Compound) -> Compound {
        let mut c = data.clone();
        let old_pos = doubles(&c, "Pos");
        if let Some(p) = old_pos {
            set_doubles(&mut c, "Pos", self.point(p));
        }
        if let Some(m) = doubles(&c, "Motion") {
            set_doubles(&mut c, "Motion", self.vector(m));
        }
        if let Some(Tag::List(rotation)) = c.get("Rotation")
            && let Some(Tag::Float(yaw)) = rotation.iter().next()
        {
            let pitch = rotation.iter().nth(1).cloned().unwrap_or(Tag::Float(0.0));
            if let Ok(list) = List::from_items(vec![Tag::Float(self.transform.yaw(*yaw)), pitch]) {
                c.insert("Rotation", Tag::List(list));
            }
        }
        self.hanging(&mut c, data, old_pos);
        // A painting of a Bedrock world says itself which way it faces.
        if let Some(Tag::Compound(b)) = c.get_mut("bedrock") {
            cubit_bedrock::paintings::turn(b, |way| self.transform.direction(way));
        }
        for key in BLOCK_POSITIONS {
            match c.get(key) {
                Some(Tag::IntArray(v)) if v.len() == 3 => {
                    let n = self.cell([v[0], v[1], v[2]]);
                    c.insert(key, Tag::IntArray(n.to_vec()));
                }
                Some(Tag::Compound(p)) => {
                    if let (Some(x), Some(y), Some(z)) = (p.get_i64("X"), p.get_i64("Y"), p.get_i64("Z")) {
                        let n = self.cell([x, y, z].map(|v| i32::try_from(v).unwrap_or(0)));
                        let mut p = p.clone();
                        p.insert("X", Tag::Int(n[0]));
                        p.insert("Y", Tag::Int(n[1]));
                        p.insert("Z", Tag::Int(n[2]));
                        c.insert(key, Tag::Compound(p));
                    }
                }
                _ => {}
            }
        }
        self.leash(&mut c);
        self.references(&mut c);
        if let Some(u) = uuid_of(&c)
            && let Some(&new) = self.uuids.get(&u)
        {
            set_uuid(&mut c, new);
        }
        if let Some(Tag::List(passengers)) = c.get("Passengers") {
            let placed: Vec<Tag> = passengers
                .iter()
                .filter_map(Tag::as_compound)
                .map(|p| Tag::Compound(self.place(p)))
                .collect();
            let list = if placed.is_empty() {
                List::empty(TagKind::End)
            } else {
                List::from_items(placed).unwrap_or(List::empty(TagKind::End))
            };
            c.insert("Passengers", Tag::List(list));
        }
        c
    }

    /// Moves a hanging entity's block and turns its facing.
    fn hanging(&self, c: &mut Compound, original: &Compound, old_pos: Option<[f64; 3]>) {
        let painting = original.get_str("id").is_some_and(|id| id.ends_with("painting"));
        let facing_key =
            ["Facing", "facing"].into_iter().find(|k| matches!(original.get(k), Some(Tag::Byte(_))));
        let tile = match (
            original.get("TileX"),
            original.get("TileY"),
            original.get("TileZ"),
            original.get("block_pos"),
        ) {
            (Some(Tag::Int(x)), Some(Tag::Int(y)), Some(Tag::Int(z)), _) => Some([*x, *y, *z]),
            (_, _, _, Some(Tag::IntArray(v))) if v.len() == 3 => Some([v[0], v[1], v[2]]),
            _ => None,
        };
        let Some(tile) = tile else { return };
        let order: &[&str] = if painting { &FACING_2D } else { &FACING_3D };
        let facing = facing_key.and_then(|k| match original.get(k) {
            Some(Tag::Byte(b)) => usize::try_from(*b).ok().and_then(|i| order.get(i)).copied(),
            _ => None,
        });
        let new_tile = match (facing, old_pos) {
            // From the entity's centre: the offset from its block's centre,
            // across the facing, along it (to the side the game widens to)
            // and up, is kept in the turned frame.
            (Some(f), Some(pos)) => {
                let new_f = self.transform.direction(f);
                let d = [0, 1, 2].map(|i| pos[i] - (f64::from(tile[i]) + 0.5));
                let (fv, nfv) = (direction_vector(f), direction_vector(new_f));
                let n = dot(d, fv);
                let (side, new_side) =
                    (direction_vector(counterclockwise(f)), direction_vector(counterclockwise(new_f)));
                let l = dot(d, side);
                let rest = [0, 1, 2].map(|i| d[i] - n * fv[i] - l * side[i]);
                // What is left is vertical for a wall, horizontal for a floor or ceiling.
                let rest = self.vector(rest);
                let new_d = [0, 1, 2].map(|i| n * nfv[i] + l * new_side[i] + rest[i]);
                let centre = self.point(pos);
                // Rounding: the computed centre is exact up to floating point.
                #[allow(clippy::cast_possible_truncation)]
                let cell = [0, 1, 2].map(|i| (centre[i] - new_d[i] - 0.5).round() as i32);
                if let Some(k) = facing_key
                    && let Some(i) = order.iter().position(|d| *d == new_f)
                {
                    c.insert(k, Tag::Byte(i8::try_from(i).unwrap_or(0)));
                }
                cell
            }
            _ => self.cell(tile),
        };
        if c.get("TileX").is_some() {
            c.insert("TileX", Tag::Int(new_tile[0]));
            c.insert("TileY", Tag::Int(new_tile[1]));
            c.insert("TileZ", Tag::Int(new_tile[2]));
        }
        if matches!(c.get("block_pos"), Some(Tag::IntArray(_))) {
            c.insert("block_pos", Tag::IntArray(new_tile.to_vec()));
        }
    }

    /// The entities a carried Bedrock entity names by UUID
    /// ([`cubit_bedrock::ENTITY_REFS`]: its riders, leash holder and owner):
    /// each copied with it becomes its copy; the others stay as named.
    fn references(&self, c: &mut Compound) {
        let Some(Tag::Compound(mut refs)) = c.get(cubit_bedrock::ENTITY_REFS).cloned() else { return };
        let follow = |t: &Tag| match t {
            Tag::IntArray(v) if v.len() == 4 => {
                let u = v.iter().fold(0u128, |acc, &w| (acc << 32) | u128::from(w.cast_unsigned()));
                match self.uuids.get(&u) {
                    Some(&new) => {
                        let mut holder = Compound::new();
                        holder.insert("UUID", Tag::IntArray(vec![0; 4]));
                        set_uuid(&mut holder, new);
                        holder.get("UUID").cloned().unwrap_or_else(|| t.clone())
                    }
                    None => t.clone(),
                }
            }
            other => other.clone(),
        };
        let keys: Vec<_> = refs.iter().map(|(k, _)| k.clone()).collect();
        for k in keys {
            let now = match refs.get(&k.to_string_lossy()) {
                Some(Tag::List(list)) => {
                    let items: Vec<Tag> = list.iter().map(follow).collect();
                    Tag::List(List::from_items(items).unwrap_or_else(|_| list.clone()))
                }
                Some(t) => follow(t),
                None => continue,
            };
            refs.insert(k, now);
        }
        c.insert(cubit_bedrock::ENTITY_REFS, Tag::Compound(refs));
    }

    /// A leash to a copied entity follows it to its copy; one to a knot
    /// moves with the knot.
    fn leash(&self, c: &mut Compound) {
        for key in ["leash", "Leash"] {
            match c.get(key).cloned() {
                Some(Tag::IntArray(v)) if v.len() == 3 => {
                    c.insert(key, Tag::IntArray(self.cell([v[0], v[1], v[2]]).to_vec()));
                }
                Some(Tag::Compound(mut l)) => {
                    if let Some(u) = uuid_of(&l)
                        && let Some(&new) = self.uuids.get(&u)
                    {
                        set_uuid(&mut l, new);
                    } else if let (Some(x), Some(y), Some(z)) =
                        (l.get_i64("X"), l.get_i64("Y"), l.get_i64("Z"))
                    {
                        let n = self.cell([x, y, z].map(|v| i32::try_from(v).unwrap_or(0)));
                        l.insert("X", Tag::Int(n[0]));
                        l.insert("Y", Tag::Int(n[1]));
                        l.insert("Z", Tag::Int(n[2]));
                    }
                    c.insert(key, Tag::Compound(l));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::cast_possible_truncation, reason = "test positions are small")]
mod tests {
    use super::*;
    use crate::transform::{Mirror, Rotation};

    fn frame(facing: i8, tile: [i32; 3], pos: [f64; 3]) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String("minecraft:item_frame".into()));
        set_doubles(&mut c, "Pos", pos);
        c.insert("Facing", Tag::Byte(facing));
        c.insert("TileX", Tag::Int(tile[0]));
        c.insert("TileY", Tag::Int(tile[1]));
        c.insert("TileZ", Tag::Int(tile[2]));
        c.insert("UUID", Tag::IntArray(vec![1, 2, 3, 4]));
        c.insert("Rotation", Tag::List(List::from_items(vec![Tag::Float(180.0), Tag::Float(0.0)]).unwrap()));
        c
    }

    #[test]
    fn an_item_frame_turns_with_its_wall() {
        // On the south face of a block at the box's north edge: in block (1, 0, 0)
        // of a 3 x 1 x 2 box, facing south (3), near the cell's north side.
        let f = frame(3, [1, 0, 0], [1.5, 0.5, 0.03125]);
        let cw = Transform::new(Rotation::Clockwise90, Mirror::None);
        let placer = Placer::new([&f], cw, [3, 1, 2], [0, 0, 0], [10, 0, 10]);
        let p = placer.place(&f);
        // Turned: the cell (1, 0) lands on (2 - 0 - 1 + ..): see Transform::in_box.
        let cell = cw.in_box([1, 0, 0], [3, 1, 2]);
        assert_eq!(p.get("TileX"), Some(&Tag::Int(10 + cell[0])));
        assert_eq!(p.get("TileZ"), Some(&Tag::Int(10 + cell[2])));
        assert_eq!(p.get("Facing"), Some(&Tag::Byte(4)), "south turns to west");
        assert_ne!(p.get("UUID"), f.get("UUID"));
        let pos = doubles(&p, "Pos").unwrap();
        assert_eq!(pos[0].floor() as i32, 10 + cell[0]);
        assert_eq!(pos[2].floor() as i32, 10 + cell[2]);
        let Some(Tag::List(r)) = p.get("Rotation") else { panic!() };
        assert_eq!(r.iter().next(), Some(&Tag::Float(-90.0)));
    }

    #[test]
    fn a_wide_painting_mirrored_covers_the_mirrored_wall() {
        // A 2 wide painting facing south (0 in the 2D order) whose block is
        // (1, 0, 0); the game widens it to the counterclockwise side (east),
        // so its centre is at x 2.0, covering blocks 1 and 2.
        let mut p = Compound::new();
        p.insert("id", Tag::String("minecraft:painting".into()));
        set_doubles(&mut p, "Pos", [2.0, 0.5, 0.03125]);
        p.insert("facing", Tag::Byte(0));
        p.insert("block_pos", Tag::IntArray(vec![1, 0, 0]));
        // Mirrored east to west in a box 4 wide: blocks 1 and 2 become 2 and 1;
        // the painting still faces south and widens east, so its block is 1.
        let ew = Transform::new(Rotation::None, Mirror::EastWest);
        let placed = Placer::new([&p], ew, [4, 1, 1], [0, 0, 0], [0, 0, 0]).place(&p);
        assert_eq!(placed.get("block_pos"), Some(&Tag::IntArray(vec![1, 0, 0])));
        assert_eq!(placed.get("facing"), Some(&Tag::Byte(0)));
        assert_eq!(doubles(&placed, "Pos").unwrap()[0], 2.0);
    }

    #[test]
    fn passengers_and_leashes_follow_their_copies() {
        let mut horse = frame(0, [0, 0, 0], [0.5, 0.0, 0.5]);
        horse.remove("TileX");
        horse.insert("id", Tag::String("minecraft:horse".into()));
        let mut rider = horse.clone();
        rider.insert("UUID", Tag::IntArray(vec![5, 6, 7, 8]));
        horse.insert("Passengers", Tag::List(List::from_items(vec![Tag::Compound(rider)]).unwrap()));
        let mut pig = horse.clone();
        pig.remove("Passengers");
        pig.insert("UUID", Tag::IntArray(vec![9, 9, 9, 9]));
        let mut leash = Compound::new();
        leash.insert("UUID", Tag::IntArray(vec![1, 2, 3, 4]));
        pig.insert("leash", Tag::Compound(leash));
        let placer = Placer::new([&horse, &pig], Transform::IDENTITY, [1, 1, 1], [0, 0, 0], [5, 0, 5]);
        let h = placer.place(&horse);
        let p = placer.place(&pig);
        let Some(Tag::Compound(l)) = p.get("leash") else { panic!() };
        assert_eq!(l.get("UUID"), h.get("UUID"), "the pig is leashed to the horse's copy");
        let Some(Tag::List(riders)) = h.get("Passengers") else { panic!() };
        let r = riders.iter().next().and_then(Tag::as_compound).unwrap();
        assert_ne!(r.get("UUID"), Some(&Tag::IntArray(vec![5, 6, 7, 8])));
        assert_eq!(doubles(r, "Pos").unwrap()[0], 5.5);

        // A restore keeps the UUIDs it is told to, and what refers to them follows.
        let keep: std::collections::HashSet<u128> = [uuid_of(&horse).unwrap()].into();
        let placer =
            Placer::new([&horse, &pig], Transform::IDENTITY, [1, 1, 1], [0, 0, 0], [0, 0, 0]).keeping(&keep);
        let (h, p) = (placer.place(&horse), placer.place(&pig));
        assert_eq!(h.get("UUID"), horse.get("UUID"), "kept");
        assert_ne!(p.get("UUID"), pig.get("UUID"), "not kept: a new one");
        let Some(Tag::Compound(l)) = p.get("leash") else { panic!() };
        assert_eq!(l.get("UUID"), horse.get("UUID"), "the leash still names the horse");
        let mut all = std::collections::HashSet::new();
        uuids_of(&horse, &mut all);
        assert_eq!(all.len(), 2, "the horse and its rider");
    }
}
