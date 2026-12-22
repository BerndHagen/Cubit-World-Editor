//! The maps of a converted world: what a filled map shows is kept beside the
//! chunks, in a file for each number the map items name.
//!
//! The numbers stay, so every map item shows what it showed. A colour an
//! older version cannot draw becomes the closest it has. A map of a dimension
//! the new world does not have, such as one a server added, stays the picture
//! it is: it is locked, or the game would draw the Overworld over it.
//!
//! Between the editions each map is drawn anew: Bedrock keeps red, green and
//! blue where Java keeps the number of a colour. The colours of both are the
//! same but for a few of Bedrock's, such as water by its depth.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use cubit_bedrock::map_marks;
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};

use super::{Target, bedrock_error, compound_list, error, write_gz};
use crate::layout::DIMENSIONS_FOLDER;
use crate::map_items::{MapNumbers, MarkedMaps, bedrock_id, number_of};
use crate::players::read_compound;
use crate::{Error, Result};

/// A map has 128 x 128 pixels.
pub(super) const PIXELS: usize = 128 * 128;
/// The first data version with dimensions by name.
const V1_16: i32 = 2566;

/// A banner a map was held against.
struct Banner {
    pos: [i32; 3],
    color: String,
    /// In the form of the data version it is read as.
    name: Option<Tag>,
}

/// An item frame a map hangs in.
struct Frame {
    pos: [i32; 3],
    rotation: i32,
    entity: i32,
}

/// What a map shows and where it is, as every version keeps it.
pub(super) struct Map {
    pub dimension: String,
    pub center: [i32; 2],
    /// 0 for a block a pixel, up to 4 for 16.
    pub scale: i8,
    pub pixels: Vec<u8>,
    tracking: bool,
    unlimited: bool,
    pub locked: bool,
    banners: Vec<Banner>,
    frames: Vec<Frame>,
    /// What it marks for its items to say, of a Bedrock map: as `map_decorations`.
    marks: Compound,
}

fn int(c: &Compound, key: &str) -> Option<i32> {
    c.get_i64(key).and_then(|n| i32::try_from(n).ok())
}

/// A place, as three numbers since 1.20.5 and by name before.
fn place(c: &Compound) -> Option<[i32; 3]> {
    if let Some(Tag::IntArray(p)) = c.get("pos") {
        return p.as_slice().try_into().ok();
    }
    let p = c.get_compound("Pos")?;
    Some([int(p, "X")?, int(p, "Y")?, int(p, "Z")?])
}

/// What an entry of a map holds under its name since 1.20.5 or the one before.
fn either<'c>(c: &'c Compound, new: &str, old: &str) -> Option<&'c Tag> {
    c.get(new).or_else(|| c.get(old))
}

impl Map {
    /// Reads the `data` of a map file saved at `version`; `None` where it is no map.
    fn read(c: &Compound, version: i32) -> Option<Self> {
        let Some(Tag::ByteArray(pixels)) = c.get("colors") else { return None };
        if pixels.len() != PIXELS {
            return None;
        }
        let dimension = match c.get("dimension") {
            Some(Tag::String(s)) => s.as_str()?.to_owned(),
            Some(n) => match n.as_i64()? {
                -1 => "minecraft:the_nether".to_owned(),
                0 => "minecraft:overworld".to_owned(),
                1 => "minecraft:the_end".to_owned(),
                _ => return None,
            },
            None => "minecraft:overworld".to_owned(),
        };
        let flag = |key: &str, usual: bool| c.get_i64(key).map_or(usual, |n| n != 0);
        let banners = compound_list(c, "banners").filter_map(|b| {
            Some(Banner {
                pos: place(b)?,
                color: either(b, "color", "Color").and_then(Tag::as_str).unwrap_or("white").to_owned(),
                name: either(b, "name", "Name").map(|n| cubit_datafix::text(n, version, i32::MAX)),
            })
        });
        let frames = compound_list(c, "frames").filter_map(|f| {
            let number = |new, old| either(f, new, old)?.as_i64().and_then(|n| i32::try_from(n).ok());
            Some(Frame {
                pos: place(f)?,
                rotation: number("rotation", "Rotation").unwrap_or(0),
                entity: number("entity_id", "EntityId").unwrap_or(0),
            })
        });
        Some(Self {
            dimension,
            center: [int(c, "xCenter")?, int(c, "zCenter")?],
            scale: c.get_i64("scale").and_then(|n| i8::try_from(n.clamp(0, 4)).ok()).unwrap_or(0),
            pixels: pixels.iter().map(|p| p.cast_unsigned()).collect(),
            tracking: flag("trackingPosition", true),
            unlimited: flag("unlimitedTracking", false),
            locked: flag("locked", false),
            banners: banners.collect(),
            frames: frames.collect(),
            marks: Compound::new(),
        })
    }

    /// The `data` of its file at `version`.
    fn write(&self, version: i32) -> Result<Compound> {
        let mut c = Compound::new();
        let known = self.known_to(Target::Java(version));
        let dimension = if version >= V1_16 {
            Tag::String(self.dimension.as_str().into())
        } else {
            match self.dimension.as_str() {
                "minecraft:the_nether" => Tag::Int(-1),
                "minecraft:the_end" => Tag::Int(1),
                _ => Tag::Int(0),
            }
        };
        c.insert("dimension", dimension);
        c.insert("xCenter", Tag::Int(self.center[0]));
        c.insert("zCenter", Tag::Int(self.center[1]));
        c.insert("scale", Tag::Byte(self.scale));
        let pixels = self.pixels.iter().map(|p| cubit_registry::map_pixel_in(*p, version).cast_signed());
        c.insert("colors", Tag::ByteArray(pixels.collect()));
        for (key, on) in [
            ("trackingPosition", self.tracking),
            ("unlimitedTracking", self.unlimited),
            ("locked", self.locked || !known),
        ] {
            c.insert(key, Tag::Byte(i8::from(on)));
        }
        let lower = version >= cubit_datafix::V1_20_5;
        let entry = |pos: [i32; 3]| {
            let mut e = Compound::new();
            if lower {
                e.insert("pos", Tag::IntArray(pos.to_vec()));
            } else {
                let mut p = Compound::new();
                for (key, n) in ["X", "Y", "Z"].into_iter().zip(pos) {
                    p.insert(key, Tag::Int(n));
                }
                e.insert("Pos", Tag::Compound(p));
            }
            e
        };
        let named = |new: &'static str, old: &'static str| if lower { new } else { old };
        let banners = self.banners.iter().map(|b| {
            let mut e = entry(b.pos);
            e.insert(named("color", "Color"), Tag::String(b.color.as_str().into()));
            if let Some(name) = &b.name {
                e.insert(named("name", "Name"), cubit_datafix::text(name, i32::MAX, version));
            }
            Tag::Compound(e)
        });
        c.insert("banners", super::list(banners.collect())?);
        let frames = self.frames.iter().map(|f| {
            let mut e = entry(f.pos);
            e.insert(named("rotation", "Rotation"), Tag::Int(f.rotation));
            e.insert(named("entity_id", "EntityId"), Tag::Int(f.entity));
            Tag::Compound(e)
        });
        c.insert("frames", super::list(frames.collect())?);
        Ok(c)
    }

    /// Whether the new world has the dimension it shows.
    fn known_to(&self, target: Target) -> bool {
        matches!(
            self.dimension.as_str(),
            "minecraft:overworld" | "minecraft:the_nether" | "minecraft:the_end"
        ) || matches!(target, Target::Java(version) if version >= V1_16)
    }
}

/// Where a Java world of `version` keeps map `number`, and the last number given out.
fn map_file(number: i64, version: i32) -> String {
    if version >= DIMENSIONS_FOLDER {
        format!("data/minecraft/maps/{number}.dat")
    } else {
        format!("data/map_{number}.dat")
    }
}

fn last_file(version: i32) -> &'static str {
    if version >= DIMENSIONS_FOLDER { "data/minecraft/maps/last_id.dat" } else { "data/idcounts.dat" }
}

/// Maps by their numbers.
pub(super) type Maps = Vec<(i64, Map)>;

/// The maps of a Java world, and the names of files that are none.
pub(super) fn read_maps(world: &Path) -> Result<(Maps, Vec<String>)> {
    let (mut maps, mut unreadable) = (Vec::new(), Vec::new());
    for (folder, before) in [("data/minecraft/maps", ""), ("data", "map_")] {
        let dir = world.join(folder);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(Error::io(&dir, e)),
        };
        for entry in entries {
            let name = entry.map_err(|e| Error::io(&dir, e))?.file_name().to_string_lossy().into_owned();
            let number = name.strip_prefix(before).and_then(|n| n.strip_suffix(".dat")?.parse::<i64>().ok());
            let Some(number) = number.filter(|n| *n >= 0) else { continue };
            let doc = read_compound(&dir.join(&name));
            let map = doc
                .as_ref()
                .and_then(|doc| Map::read(doc.get_compound("data")?, int(doc, "DataVersion").unwrap_or(0)));
            match map {
                Some(map) => maps.push((number, map)),
                None => unreadable.push(format!("{folder}/{name}")),
            }
        }
    }
    maps.sort_by_key(|(n, _)| *n);
    // A world the game moved to the new folder keeps no old files; a copy put together by hand may.
    maps.dedup_by_key(|(n, _)| *n);
    Ok((maps, unreadable))
}

/// Writes maps into a Java world of `version`.
pub(super) fn write_maps(world: &Path, maps: &[(i64, Map)], last: i64, version: i32) -> Result<()> {
    let file = |c: Compound| {
        let mut doc = Compound::new();
        doc.insert("data", Tag::Compound(c));
        doc.insert("DataVersion", Tag::Int(version));
        NamedTag::new(Tag::Compound(doc))
    };
    for (number, map) in maps {
        write_gz(&world.join(map_file(*number, version)), &file(map.write(version)?))?;
    }
    let last = maps.iter().map(|(n, _)| *n).fold(last, i64::max);
    if last >= 0 {
        // Without it the next map drawn would take the number of one there is.
        let mut c = Compound::new();
        let last =
            i32::try_from(last).map_err(|_| error("the world's maps have numbers past all counting"))?;
        c.insert("map", Tag::Int(last));
        write_gz(&world.join(last_file(version)), &file(c))?;
    }
    Ok(())
}

/// The last map number a Java world gave out; -1 for none.
fn last_number(world: &Path) -> i64 {
    [last_file(i32::MAX), last_file(0)]
        .iter()
        .filter_map(|f| {
            let doc = read_compound(&world.join(f))?;
            // Before 1.13 the counts are the file itself.
            doc.get_compound("data").unwrap_or(&doc).get_i64("map")
        })
        .max()
        .unwrap_or(-1)
}

fn counted(n: u64) -> String {
    if n == 1 { "1 map".to_owned() } else { format!("{n} maps") }
}

/// The maps of the source, to go along with the world.
pub(super) struct Carried {
    maps: Maps,
    /// The last number the source gave out.
    last: i64,
    unreadable: Vec<String>,
    /// What the map items are to say, between the editions; else they keep their numbers.
    pub numbers: Option<MapNumbers>,
}

impl Carried {
    pub(super) fn read(source: &Path, is_bedrock: bool, target: Target) -> Result<Self> {
        if is_bedrock {
            let (maps, numbers, unreadable) = read_bedrock_maps(source)?;
            return Ok(Self { maps, last: -1, unreadable, numbers: Some(MapNumbers::ToJava(numbers)) });
        }
        let (maps, unreadable) = read_maps(source)?;
        let numbers = (target == Target::Bedrock)
            .then(|| MapNumbers::ToBedrock(MarkedMaps::new(maps.iter().map(|(n, _)| *n))));
        Ok(Self { maps, last: last_number(source), unreadable, numbers })
    }

    /// Writes them into the new world; returns notes on them.
    pub(super) fn write(&self, world: &Path, target: Target) -> Result<Vec<String>> {
        let mut notes = Vec::new();
        match target {
            Target::Java(version) => write_maps(world, &self.maps, self.last, version)?,
            Target::Bedrock => {
                if self.maps.iter().any(|(_, m)| !m.banners.is_empty()) {
                    notes.push(
                        "Banners marked on maps are the green mark of Bedrock's maps, without their colours and names."
                            .to_owned(),
                    );
                }
                let marks = |number| match &self.numbers {
                    Some(MapNumbers::ToBedrock(maps)) => maps.marks(number),
                    _ => Vec::new(),
                };
                let unknown = write_bedrock_maps(world, &self.maps, marks)?;
                if !unknown.is_empty() {
                    let named = unknown.into_iter().collect::<Vec<_>>().join(", ");
                    notes.push(format!("Marks on maps that Bedrock has not are left out: {named}."));
                }
            }
        }
        if !self.maps.is_empty() {
            let numbers = if self.numbers.is_none() { ", under the same numbers" } else { "" };
            notes.push(format!("{} converted{numbers}.", counted(self.maps.len() as u64)));
        }
        let locked = self.maps.iter().filter(|(_, m)| !m.locked && !m.known_to(target)).count() as u64;
        if locked > 0 {
            notes.push(format!(
                "{} of dimensions the new world does not have locked, to keep what they show.",
                counted(locked)
            ));
        }
        if !self.unreadable.is_empty() {
            let named = self.unreadable.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", ");
            let more = self.unreadable.len().saturating_sub(5);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            notes.push(format!("Maps that could not be read: {named}{more}."));
        }
        Ok(notes)
    }
}

// ----- Bedrock

/// What a Bedrock world keeps its maps under, with their id after it.
const BEDROCK_KEY: &str = "map_";
/// The parent of a map there is no larger one of.
const NO_PARENT: i64 = -1;

impl Map {
    fn bedrock_dimension(&self) -> i8 {
        match self.dimension.as_str() {
            "minecraft:the_nether" => 1,
            "minecraft:the_end" => 2,
            _ => 0,
        }
    }

    /// Reads a Bedrock map's record; `None` where it is none.
    fn of_bedrock(c: &Compound, known: &mut HashMap<[u8; 3], u8>) -> Option<Self> {
        let Some(Tag::ByteArray(colors)) = c.get("colors") else { return None };
        if colors.len() != PIXELS * 4 {
            return None;
        }
        let dimension = match c.get_i64("dimension")? {
            0 => "minecraft:overworld",
            1 => "minecraft:the_nether",
            2 => "minecraft:the_end",
            _ => return None,
        };
        let pixels = colors.as_chunks::<4>().0.iter().map(|p| {
            let [r, g, b, a] = [0, 1, 2, 3].map(|i| p[i].cast_unsigned());
            if a == 0 {
                return 0;
            }
            *known.entry([r, g, b]).or_insert_with(|| cubit_registry::map_pixel([r, g, b], i32::MAX))
        });
        let flag = |key: &str| c.get_i64(key).is_some_and(|n| n != 0);
        Some(Self {
            dimension: dimension.to_owned(),
            center: [int(c, "xCenter")?, int(c, "zCenter")?],
            scale: c.get_i64("scale").and_then(|n| i8::try_from(n.clamp(0, 4)).ok()).unwrap_or(0),
            pixels: pixels.collect(),
            tracking: true,
            unlimited: flag("unlimitedTracking"),
            locked: flag("mapLocked"),
            banners: Vec::new(),
            frames: Vec::new(),
            marks: java_marks(c),
        })
    }

    /// A mark at a block as Bedrock's records keep it; `None` past the map's edge.
    fn bedrock_mark(&self, sign: i32, at: [f64; 2], degrees: f64) -> Option<Compound> {
        // In halves of a pixel from the middle.
        let spot = [0, 1].map(|i| (at[i] - f64::from(self.center[i])) * 2.0 / f64::from(1 << self.scale));
        if spot.iter().any(|v| !(-128.0..128.0).contains(v)) {
            return None;
        }
        #[allow(clippy::cast_possible_truncation)]
        let whole = |v: f64| Tag::Int(v as i32);
        let mut data = Compound::new();
        data.insert("rot", whole((degrees * 16.0 / 360.0).round().rem_euclid(16.0)));
        data.insert("type", Tag::Int(sign));
        data.insert("x", whole(spot[0]));
        data.insert("y", whole(spot[1]));
        let mut key = Compound::new();
        key.insert("blockX", whole(at[0].floor()));
        key.insert("blockY", Tag::Int(64));
        key.insert("blockZ", whole(at[1].floor()));
        key.insert("type", Tag::Int(1));
        let mut c = Compound::new();
        c.insert("data", Tag::Compound(data));
        c.insert("key", Tag::Compound(key));
        Some(c)
    }

    /// What it marks in Bedrock: its banners, and `marks`, which its items
    /// say. Those of a kind Bedrock has not are named in `unknown`. The game
    /// marks the frames it hangs in itself.
    fn bedrock_marks(&self, marks: &[Compound], unknown: &mut BTreeSet<String>) -> Result<Tag> {
        let mut out = Vec::new();
        for b in &self.banners {
            let at = [f64::from(b.pos[0]), f64::from(b.pos[2])];
            out.extend(self.bedrock_mark(map_marks::FRAME, at, 180.0));
        }
        for m in marks {
            let kind = m.get_str("type").unwrap_or_default();
            let Some(sign) = map_marks::sign(kind) else {
                unknown.insert(kind.trim_start_matches("minecraft:").replace('_', " "));
                continue;
            };
            let number = |key| m.get(key).and_then(Tag::as_f64).unwrap_or(0.0);
            out.extend(self.bedrock_mark(sign, [number("x"), number("z")], number("rotation")));
        }
        super::list(out.into_iter().map(Tag::Compound).collect())
    }

    /// Its record in a Bedrock world, and those of the larger maps around
    /// it, blank, which the game makes with each map and turns to when it is
    /// made to show more.
    fn bedrock_records(&self, id: i64, marks: &Tag) -> Vec<(i64, Compound)> {
        let dimension = self.bedrock_dimension();
        let locked = self.locked || !self.known_to(Target::Bedrock);
        let record = |id: i64, scale: i8, center: [i32; 2], colors: Vec<i8>| {
            let own = scale == self.scale;
            let byte = |on: bool| Tag::Byte(i8::from(on && own));
            let mut c = Compound::new();
            c.insert("colors", Tag::ByteArray(colors));
            let marks = if own { marks.clone() } else { Tag::List(List::empty(TagKind::End)) };
            c.insert("decorations", marks);
            c.insert("dimension", Tag::Byte(dimension));
            c.insert("fullyExplored", Tag::Byte(0));
            c.insert("height", Tag::Short(128));
            c.insert("mapId", Tag::Long(id));
            c.insert("mapLocked", byte(locked));
            c.insert("parentMapId", Tag::Long(if scale < 4 { id + 1 } else { NO_PARENT }));
            c.insert("scale", Tag::Byte(scale));
            c.insert("unlimitedTracking", byte(self.unlimited));
            c.insert("width", Tag::Short(128));
            c.insert("xCenter", Tag::Int(center[0]));
            c.insert("zCenter", Tag::Int(center[1]));
            (id, c)
        };
        let colors = self.pixels.iter().flat_map(|p| match cubit_registry::map_pixel_color(*p) {
            Some([r, g, b]) => [r, g, b, 255].map(u8::cast_signed),
            None => [0; 4],
        });
        let mut out = vec![record(id, self.scale, self.center, colors.collect())];
        for (n, scale) in (1..).zip(self.scale + 1..=4) {
            // Maps of a scale lie side by side, the first from -64.
            let size = 128i64 << scale;
            let center = self.center.map(|v| {
                let c = (i64::from(v) + 64).div_euclid(size) * size + size / 2 - 64;
                i32::try_from(c).unwrap_or(v)
            });
            out.push(record(id + n, scale, center, vec![0; PIXELS * 4]));
        }
        out
    }
}

/// Writes maps into a Bedrock world, each with what `marks` gives for its
/// number; returns the marks Bedrock has not.
fn write_bedrock_maps(
    world: &Path,
    maps: &Maps,
    marks: impl Fn(i64) -> Vec<Compound>,
) -> Result<BTreeSet<String>> {
    let mut made = bedrock_error(cubit_bedrock::World::open(world))?;
    let mut unknown = BTreeSet::new();
    for (number, map) in maps {
        let marks = map.bedrock_marks(&marks(*number), &mut unknown)?;
        let changes = map.bedrock_records(bedrock_id(*number), &marks).into_iter().map(|(id, c)| {
            let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Bedrock)
                .map_err(|e| error(e.to_string()))?;
            Ok(cubit_leveldb::Change::Put(format!("{BEDROCK_KEY}{id}").into_bytes(), bytes))
        });
        bedrock_error(made.db.write(&changes.collect::<Result<Vec<_>>>()?))?;
    }
    Ok(unknown)
}

/// What a Bedrock record marks but for frames, which Java marks itself, as
/// a map item's `map_decorations`.
fn java_marks(c: &Compound) -> Compound {
    let mut out = Compound::new();
    for d in compound_list(c, "decorations") {
        let (Some(data), Some(key)) = (d.get_compound("data"), d.get_compound("key")) else { continue };
        let sign = data.get_i64("type").filter(|n| *n != i64::from(map_marks::FRAME));
        let Some(kind) = sign.and_then(map_marks::java_sign) else { continue };
        let (Some(x), Some(z)) = (int(key, "blockX"), int(key, "blockZ")) else { continue };
        let turn = data.get_i64("rot").and_then(|n| u8::try_from(n.rem_euclid(16)).ok()).unwrap_or(0);
        let mut mark = Compound::new();
        mark.insert("type", Tag::String(format!("minecraft:{kind}").into()));
        mark.insert("x", Tag::Double(f64::from(x)));
        mark.insert("z", Tag::Double(f64::from(z)));
        mark.insert("rotation", Tag::Float(f32::from(turn) * 22.5));
        // The game calls the one of an explorer map so.
        let name = if out.is_empty() { "+".to_owned() } else { format!("+{}", out.len()) };
        out.insert(name, Tag::Compound(mark));
    }
    out
}

/// Whether a record has a map's colours, none of them drawn.
fn is_blank(c: &Compound) -> bool {
    matches!(c.get("colors"), Some(Tag::ByteArray(a)) if a.iter().all(|b| *b == 0))
}

/// Bedrock's maps by id: the number each gets, and its marks.
type BedrockMaps = HashMap<i64, (i32, Compound)>;

/// The maps of a Bedrock world with the number each gets, by its id: the one
/// it had in Java where Cubit made the world, else the next free. The blank
/// larger maps the game makes around each are left out.
fn read_bedrock_maps(world: &Path) -> Result<(Maps, BedrockMaps, Vec<String>)> {
    let made = bedrock_error(cubit_bedrock::World::open(world))?;
    let ids: Vec<i64> = made
        .db
        .keys()
        .filter_map(|k| std::str::from_utf8(k).ok()?.strip_prefix(BEDROCK_KEY)?.parse().ok())
        .collect();
    let (mut found, mut unreadable) = (Vec::new(), Vec::new());
    let (mut parents, mut colors) = (HashSet::new(), HashMap::new());
    for id in ids {
        let key = format!("{BEDROCK_KEY}{id}");
        let bytes = bedrock_error(made.db.get(key.as_bytes()))?.unwrap_or_default();
        let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Bedrock).ok().map(|(doc, _)| doc.tag);
        let Some(Tag::Compound(c)) = doc else {
            unreadable.push(key);
            continue;
        };
        match Map::of_bedrock(&c, &mut colors) {
            Some(map) => {
                parents.extend(c.get_i64("parentMapId"));
                found.push((id, map));
            }
            // One the game set aside and never drew: its dimension is whatever was in memory.
            None if is_blank(&c) => {}
            None => unreadable.push(key),
        }
    }
    found.retain(|(id, map)| !parents.contains(id) || map.pixels.iter().any(|p| *p != 0));
    // The game counts the ids of one session down from a multiple of 2^32, so by their size the newest come first.
    found.sort_by_key(|(id, _)| (*id < 0, id.unsigned_abs().div_euclid(1 << 32), *id));
    let own = |id: i64| number_of(id).and_then(|n| i32::try_from(n).ok());
    let taken: HashSet<i32> = found.iter().filter_map(|(id, _)| own(*id)).collect();
    let mut free = (0..i32::MAX).filter(|n| !taken.contains(n));
    let mut numbers = HashMap::new();
    let mut maps = Vec::new();
    for (id, map) in found {
        let Some(number) = own(id).or_else(|| free.next()) else { continue };
        numbers.insert(id, (number, map.marks.clone()));
        maps.push((i64::from(number), map));
    }
    Ok((maps, numbers, unreadable))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Map {
        let mut pixels = vec![4u8; PIXELS];
        pixels[5] = 59 * 4 + 2; // Deepslate, since 1.17.
        Map {
            dimension: "minecraft:the_nether".to_owned(),
            center: [64, -192],
            scale: 2,
            pixels,
            tracking: true,
            unlimited: false,
            locked: true,
            banners: vec![Banner {
                pos: [1, 70, -3],
                color: "red".to_owned(),
                name: Some(Tag::String("Home".into())),
            }],
            frames: vec![Frame { pos: [2, 71, 9], rotation: 90, entity: 7 }],
            marks: Compound::new(),
        }
    }

    #[test]
    fn a_map_is_kept_as_each_version_keeps_it() {
        let old = map().write(1976).unwrap();
        assert_eq!(old.get("dimension"), Some(&Tag::Int(-1)));
        let banner = compound_list(&old, "banners").next().unwrap();
        assert_eq!(banner.get_str("Name"), Some("\"Home\""));
        assert_eq!(banner.get_compound("Pos").and_then(|p| p.get_i64("Y")), Some(70));
        let mid = map().write(4189).unwrap();
        let banner = compound_list(&mid, "banners").next().unwrap();
        assert_eq!((banner.get_str("name"), banner.get_str("color")), (Some("\"Home\""), Some("red")));
        assert_eq!(banner.get("pos"), Some(&Tag::IntArray(vec![1, 70, -3])));
        for version in [1976, 2586, 3337, 4189, 5023] {
            let c = map().write(version).unwrap();
            let back = Map::read(&c, version).unwrap();
            assert_eq!(back.write(5141).unwrap().get("banners"), map().write(5141).unwrap().get("banners"));
            assert_eq!((back.center, back.scale, back.locked), ([64, -192], 2, true));
            assert_eq!(back.frames[0].entity, 7);
            assert_eq!(back.pixels[5] == 59 * 4 + 2, version >= 2724, "{version}");
            assert_eq!(back.pixels[6], 4);
        }
        let mut far = map();
        far.dimension = "mod:moon".to_owned();
        far.locked = false;
        // Where that is no dimension it stays the picture it is.
        let (old, new) = (far.write(1976).unwrap(), far.write(2586).unwrap());
        assert_eq!((old.get("dimension"), old.get_i64("locked")), (Some(&Tag::Int(0)), Some(1)));
        assert_eq!((new.get_str("dimension"), new.get_i64("locked")), (Some("mod:moon"), Some(0)));
        let record = &far.bedrock_records(1, &none())[0].1;
        assert_eq!((record.get_i64("dimension"), record.get_i64("mapLocked")), (Some(0), Some(1)));
    }

    fn none() -> Tag {
        Tag::List(List::empty(TagKind::End))
    }

    #[test]
    fn a_map_goes_to_bedrock_and_back() {
        let mark = |kind: &str, x: f64| {
            let mut c = Compound::new();
            c.insert("type", Tag::String(format!("minecraft:{kind}").into()));
            c.insert("x", Tag::Double(x));
            c.insert("z", Tag::Double(-200.0));
            c.insert("rotation", Tag::Float(180.0));
            c
        };
        let mut unknown = BTreeSet::new();
        let given = [mark("red_x", 74.0), mark("target_x", 64.0), mark("mansion", 900.0)];
        let marks = map().bedrock_marks(&given, &mut unknown).unwrap();
        assert_eq!(unknown.iter().collect::<Vec<_>>(), ["target x"]);
        let records = map().bedrock_records(bedrock_id(3), &marks);
        // Itself of scale 2, and the blank ones of 3 and 4 around it, centred as the server centres them.
        assert_eq!(records.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [16, 17, 18]);
        assert_eq!(records[2].1.get_i64("parentMapId"), Some(-1));
        let back = Map::of_bedrock(&records[0].1, &mut HashMap::new()).unwrap();
        // The banner is a green mark, which Java makes itself; the mansion is off the map.
        assert_eq!(compound_list(&records[0].1, "decorations").count(), 2);
        let spot = compound_list(&records[0].1, "decorations").nth(1).and_then(|d| d.get_compound("data"));
        assert_eq!(
            spot.map(|d| ["x", "y", "rot", "type"].map(|k| d.get_i64(k))),
            Some([5, -4, 8, 4].map(Some))
        );
        assert_eq!((back.marks.len(), back.marks.get_compound("+")), (1, Some(&mark("red_x", 74.0))));
        assert_eq!((back.pixels, back.dimension), (map().pixels, map().dimension));
        assert_eq!((back.center, back.scale, back.locked), ([64, -192], 2, true));
        // As the server made them around a map at -320, 192 of scale 2.
        let mut game = map();
        game.center = [-320, 192];
        let records = game.bedrock_records(1, &none());
        let center = |i: usize| ["xCenter", "zCenter"].map(|k| records[i].1.get_i64(k).unwrap());
        assert_eq!((center(1), center(2)), ([-576, 448], [-1088, 960]));
    }
}
