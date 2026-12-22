//! A chunk of before 1.13 written again: what was changed of it in 1.13.2's
//! form ([`crate::legacy`]) put back by number and metadata into the chunk
//! as it was stored, everything else of it kept as it is, the blocks of mods
//! with it.
//!
//! What a block is by number comes from the same tables that flatten it: a
//! state belongs to the number whose own state is most like it. What 1.12
//! kept beside the block (a bed's and a banner's colour, a skull's kind, a
//! flower pot's plant, a note) goes into its block entity. A block the
//! world's Minecraft did not have has no number ([`Era::number`]).
//!
//! Light and height maps are the caller's to make anew: they reach into the
//! chunks around (`cubit_world::light`).

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use cubit_chunk::{BlockState, Chunk, ChunkError};
use cubit_nbt::{Compound, List, NamedTag, Tag, TagKind};

use crate::legacy::{self, LegacyBox};
use crate::{Report, before, string};

/// Which Minecraft of before 1.13 a world is of, by its second number (12
/// for 1.12): what it has, and how it keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Era(u8);

/// The first Minecraft Cubit writes: 1.2, the first with today's region files.
const FIRST: u8 = 2;

impl Era {
    /// 1.12, which has every block that has a number.
    pub(crate) const NEWEST: Self = Self(12);

    #[cfg(test)]
    pub(crate) fn test(minor: u8) -> Self {
        Self(minor)
    }

    #[cfg(test)]
    pub(crate) fn minor(self) -> u8 {
        self.0
    }

    /// The era of a world, by its data version since 1.9; before, by what
    /// its `level.dat` (its `Data`) and one of its chunks (its `Level`) say
    /// of themselves, the oldest Minecraft that writes all of it. `None`
    /// for a world of before 1.2, whose files Cubit does not write.
    #[must_use]
    pub fn of(data_version: i32, level: &Compound, chunk: Option<&Compound>) -> Option<Self> {
        let has = |key: &str| level.contains_key(key);
        let chunk_has = |key: &str| chunk.is_some_and(|c| c.contains_key(key));
        Some(Self(match data_version {
            1139.. => 12,
            819.. => 11,
            510.. => 10,
            100.. => 9,
            _ if level.get_i64("version") != Some(19133) => return None,
            _ if has("BorderSize") || has("clearWeatherTime") || has("DifficultyLocked") => 8,
            _ if chunk_has("LightPopulated") => 7,
            _ if chunk_has("InhabitedTime") => 6,
            _ if has("GameRules") => 4,
            _ if has("initialized") || has("allowCommands") => 3,
            _ => FIRST,
        }))
    }

    /// The Minecraft it stands for, such as `1.7`.
    #[must_use]
    pub fn name(self) -> String {
        format!("1.{}", self.0)
    }

    /// Whether the era is of Minecraft 1.`minor` or later.
    #[must_use]
    pub fn since(self, minor: u8) -> bool {
        self.0 >= minor
    }

    /// The number a block has, `id << 4 | metadata`; `None` where this
    /// Minecraft has no such block.
    #[must_use]
    pub fn number(self, state: &BlockState) -> Option<u16> {
        let path = state.name.strip_prefix("minecraft:")?;
        let number = special(self, path, state).or_else(|| by_table(state))?;
        self.since(block_since(number)).then_some(number)
    }

    /// The block of a number (`id << 4 | metadata`) as 1.13.2 has it; `None`
    /// where this Minecraft writes no such number.
    #[must_use]
    pub fn block(self, number: u16) -> Option<BlockState> {
        static T: OnceLock<HashMap<u16, BlockState>> = OnceLock::new();
        let by_number = T.get_or_init(|| {
            let mut out = HashMap::new();
            for (name, entries) in table() {
                for e in entries {
                    let state = BlockState { name: name.as_str().into(), properties: e.properties.clone() };
                    out.insert(e.number, state);
                }
            }
            out
        });
        by_number.get(&number).filter(|_| self.since(block_since(number))).cloned()
    }

    /// Every block state this Minecraft has a number for, each number once,
    /// in their order.
    #[must_use]
    pub fn blocks(self) -> Vec<BlockState> {
        let mut by_number: BTreeMap<u16, BlockState> = BTreeMap::new();
        for (name, entries) in table() {
            for e in entries {
                let state = BlockState { name: name.as_str().into(), properties: e.properties.clone() };
                if self.number(&state) == Some(e.number) {
                    by_number.insert(e.number, state);
                }
            }
        }
        by_number.into_values().collect()
    }

    /// Whether this Minecraft has the biome of a number (the same until 1.13).
    #[must_use]
    pub fn has_biome(self, number: i32) -> bool {
        match number {
            0..=22 => true,
            23..=39 | 129..=167 => self.since(7),
            127 => self.since(9),
            _ => false,
        }
    }

    /// The Minecraft whose form a file of `data_version` has: a player's,
    /// saved apart from the world. Before 1.9 a file names no version, and
    /// in a world of later the game reads it as one of 1.8.
    #[must_use]
    pub fn of_file(data_version: i32, world: Self) -> Self {
        match data_version {
            1139.. => Self(12),
            819.. => Self(11),
            510.. => Self(10),
            100.. => Self(9),
            _ => Self(world.0.min(8)),
        }
    }

    /// The era of a name [`Self::name`] gives, such as `1.7`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let minor = name.strip_prefix("1.")?.parse().ok()?;
        (FIRST..=12).contains(&minor).then_some(Self(minor))
    }

    /// Whether this Minecraft has an enchantment of 1.13.2, by its name there.
    #[must_use]
    pub fn has_enchantment(self, id: &str) -> bool {
        let mut one = Compound::new();
        one.insert("id", Tag::String(id.into()));
        one.insert("lvl", Tag::Short(1));
        let mut tag = Compound::new();
        tag.insert("Enchantments", crate::list(vec![Tag::Compound(one)]));
        let mut stack = Compound::new();
        stack.insert("id", Tag::String("minecraft:diamond_sword".into()));
        stack.insert("Count", Tag::Byte(1));
        stack.insert("tag", Tag::Compound(tag));
        self.item(&mut stack).is_ok()
    }

    /// Whether this Minecraft has an item of 1.13.2, by its name there.
    #[must_use]
    pub fn has_item(self, id: &str) -> bool {
        let mut stack = Compound::new();
        stack.insert("id", Tag::String(id.into()));
        stack.insert("Count", Tag::Byte(1));
        self.item(&mut stack).is_ok()
    }

    /// Puts an item stack of 1.13.2's form into this Minecraft's. Refused,
    /// naming what, where it does not have the item or a part of it.
    pub fn item(self, stack: &mut Compound) -> Result<(), String> {
        let mut report = Report::default();
        let had = before::item(stack, self, &mut report);
        match report.lost.keys().next() {
            Some(what) if had => Err(format!("Minecraft {} cannot keep {what}", self.name())),
            Some(what) => Err(what.clone()),
            None if had => Ok(()),
            None => Err(format!("Minecraft {} does not have it", self.name())),
        }
    }

    /// Names in `report` what of a block entity or an entity of 1.13.2's
    /// form saving will leave out: items, enchantments and kinds this
    /// Minecraft does not have.
    pub fn losses(self, data: &Compound, entity: bool, report: &mut Report) {
        let mut data = data.clone();
        if entity {
            before::entity(&mut data, self, report);
        } else {
            before::block_entity(&mut data, self, report);
        }
    }

    /// Whether this Minecraft has the block, in whatever state.
    #[must_use]
    pub fn has_block(self, name: &str) -> bool {
        cubit_registry::blocks(legacy::FLATTENED).get(name).is_some_and(|_| {
            self.number(&cubit_registry::complete(&BlockState::new(name), legacy::FLATTENED)).is_some()
        })
    }
}

/// The Minecraft (its second number) a block number came with.
pub(crate) fn block_since(number: u16) -> u8 {
    let (id, meta) = (number >> 4, number & 15);
    match (id, meta) {
        (1, 1..) | (19, 1) | (97, 3..) => 8,
        (3 | 12 | 38, 1..) | (5 | 6, 4..) | (125 | 126, 4..) | (175, _) | (95 | 160..=164 | 174, _) => 7,
        (0..=124, _) => 2,
        (125..=136, _) => 3,
        (137..=145, _) => 4,
        (146..=158, _) => 5,
        (159 | 170..=173, _) => 6,
        (165..=169 | 176..=197, _) => 8,
        (198..=212 | 255, _) => 9,
        (213..=217, _) => 10,
        (218..=234, _) => 11,
        (235..=252, _) => 12,
        _ => u8::MAX,
    }
}

// ----- Blocks

/// Dyes by the number wool has.
pub(crate) const DYES: [&str; 16] = [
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

/// The kinds of skull by their number.
const SKULLS: [&str; 6] = ["skeleton", "wither_skeleton", "zombie", "player", "creeper", "dragon"];

/// What a flower pot holds: the block's name, the plant's old name and
/// metadata, and the pot's own metadata before 1.7.
const POTS: [(&str, &str, i64, u16); 20] = [
    ("potted_poppy", "minecraft:red_flower", 0, 1),
    ("potted_dandelion", "minecraft:yellow_flower", 0, 2),
    ("potted_oak_sapling", "minecraft:sapling", 0, 3),
    ("potted_spruce_sapling", "minecraft:sapling", 1, 4),
    ("potted_birch_sapling", "minecraft:sapling", 2, 5),
    ("potted_jungle_sapling", "minecraft:sapling", 3, 6),
    ("potted_red_mushroom", "minecraft:red_mushroom", 0, 7),
    ("potted_brown_mushroom", "minecraft:brown_mushroom", 0, 8),
    ("potted_cactus", "minecraft:cactus", 0, 9),
    ("potted_dead_bush", "minecraft:deadbush", 0, 10),
    ("potted_fern", "minecraft:tallgrass", 2, 11),
    ("potted_acacia_sapling", "minecraft:sapling", 4, u16::MAX),
    ("potted_dark_oak_sapling", "minecraft:sapling", 5, u16::MAX),
    ("potted_blue_orchid", "minecraft:red_flower", 1, u16::MAX),
    ("potted_allium", "minecraft:red_flower", 2, u16::MAX),
    ("potted_azure_bluet", "minecraft:red_flower", 3, u16::MAX),
    ("potted_red_tulip", "minecraft:red_flower", 4, u16::MAX),
    ("potted_orange_tulip", "minecraft:red_flower", 5, u16::MAX),
    ("potted_white_tulip", "minecraft:red_flower", 6, u16::MAX),
    ("potted_pink_tulip", "minecraft:red_flower", 7, u16::MAX),
];

fn prop(state: &BlockState, key: &str) -> u16 {
    state.property(key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The metadata of what hangs on a wall facing `facing`.
fn wall(state: &BlockState) -> u16 {
    match state.property("facing") {
        Some("south") => 3,
        Some("west") => 4,
        Some("east") => 5,
        _ => 2,
    }
}

/// The dye a block is named for, and the rest of its name.
fn dyed(path: &str) -> Option<(usize, &str)> {
    // The longest name first: light blue is not blue.
    let mut dyes: Vec<(usize, &str)> = DYES.iter().copied().enumerate().collect();
    dyes.sort_by_key(|(_, d)| std::cmp::Reverse(d.len()));
    dyes.into_iter().find_map(|(i, d)| Some((i, path.strip_prefix(d)?.strip_prefix('_')?)))
}

fn skull(path: &str) -> Option<(usize, bool)> {
    let path = path.strip_suffix("_skull").or_else(|| path.strip_suffix("_head"))?;
    let (kind, on_wall) = path.strip_suffix("_wall").map_or((path, false), |kind| (kind, true));
    SKULLS.iter().position(|s| *s == kind).map(|i| (i, on_wall))
}

/// Blocks whose number says less than their name: the rest is in the block entity.
fn special(era: Era, path: &str, state: &BlockState) -> Option<u16> {
    if let Some((kind, on_wall)) = skull(path) {
        let known = (kind != 5 || era.since(9)) && era.since(4);
        return Some(if known { 144 << 4 | if on_wall { wall(state) } else { 1 } } else { u16::MAX });
    }
    if let Some((dye, what)) = dyed(path) {
        match what {
            "bed" => {
                let red =
                    BlockState { name: "minecraft:red_bed".into(), properties: state.properties.clone() };
                return if dye == 14 || era.since(12) { by_table(&red) } else { Some(u16::MAX) };
            }
            "banner" => return Some(176 << 4 | prop(state, "rotation") & 15),
            "wall_banner" => return Some(177 << 4 | wall(state)),
            _ => {}
        }
    }
    if let Some((.., old)) = POTS.iter().find(|p| p.0 == path) {
        return Some(if era.since(7) { 140 << 4 } else { (140 << 4) | old }).filter(|n| *n != u16::MAX);
    }
    match path {
        "cave_air" | "void_air" => Some(0),
        // Not the shrub among the grasses, which looks the same.
        "dead_bush" => Some(32 << 4),
        "flower_pot" => Some(140 << 4),
        "note_block" => Some(25 << 4),
        // Still where it is a source, flowing else, which spreads as the game ticks it.
        "water" | "lava" => {
            let level = prop(state, "level");
            let still = if path == "water" { 9 } else { 11 };
            Some(if level == 0 { still << 4 } else { (still - 1) << 4 | level & 15 })
        }
        // Any uncoloured one is 1.12's own, purple.
        "shulker_box" => {
            let purple = BlockState {
                name: "minecraft:purple_shulker_box".into(),
                properties: state.properties.clone(),
            };
            by_table(&purple).or_else(|| by_table(state))
        }
        _ => None,
    }
}

struct Entry {
    number: u16,
    properties: Vec<(String, String)>,
}

/// The metadata each block id is written with, a bit each: 1.9 to 1.12 load
/// any other as air, though the tables that flatten it take it for a block.
fn written_numbers() -> [u16; 256] {
    let mut out = [0; 256];
    for line in include_str!("../data/numbers.txt").lines().filter(|l| !l.starts_with('#')) {
        if let Some((id, metas)) = line.split_once('\t')
            && let (Ok(id), Ok(metas)) = (id.parse::<usize>(), u16::from_str_radix(metas, 16))
        {
            out[id] = metas;
        }
    }
    out
}

/// Every block number the game writes, by the name it has in 1.13.2.
fn table() -> &'static HashMap<String, Vec<Entry>> {
    static T: OnceLock<HashMap<String, Vec<Entry>>> = OnceLock::new();
    T.get_or_init(|| {
        let mut out: HashMap<String, Vec<Entry>> = HashMap::new();
        let written = written_numbers();
        for number in 0..4096u16 {
            // Not the numbers of nothing, nor what its block entity or neighbours decide.
            if matches!(number >> 4, 36 | 144 | 176 | 177 | 253 | 254)
                || written[usize::from(number >> 4)] >> (number & 15) & 1 == 0
            {
                continue;
            }
            let mut none = Vec::new();
            let one =
                LegacyBox { size: [1, 1, 1], ids: &[number], block_entities: &mut none, converted: false };
            let flat = legacy::flatten_blocks(one, &mut Report::default());
            let Some(Ok(state)) = flat.state(0).map(str::parse::<BlockState>) else { continue };
            if state.name == "minecraft:air" && number != 0 {
                continue;
            }
            out.entry(state.name).or_default().push(Entry { number, properties: state.properties });
        }
        out
    })
}

/// The number whose state is most like this one; a property that tells
/// halves and kinds apart counts for more than one a neighbour decides.
fn by_table(state: &BlockState) -> Option<u16> {
    // The upper half of any tall plant is one number, which the lower half explains.
    if state.property("half") == Some("upper")
        && matches!(
            state.name.as_str(),
            "minecraft:sunflower"
                | "minecraft:lilac"
                | "minecraft:tall_grass"
                | "minecraft:large_fern"
                | "minecraft:rose_bush"
                | "minecraft:peony"
        )
    {
        return Some(175 << 4 | 8);
    }
    // The upper half of a door keeps its hinge and whether it is powered, the lower the rest.
    let upper_door = state.name.ends_with("_door") && state.property("half") == Some("upper");
    let persistent = state.property("persistent") == Some("true");
    let entries = table().get(state.name.as_str())?;
    if upper_door {
        let right = u16::from(state.property("hinge") == Some("right"));
        let powered = u16::from(state.property("powered") == Some("true"));
        return entries.first().map(|e| e.number & 0xff0 | 8 | right | powered << 1);
    }
    let score = |e: &Entry| -> i32 {
        e.properties
            .iter()
            .map(|(key, value)| {
                let same = state.property(key) == Some(value.as_str());
                match key.as_str() {
                    "half" | "type" | "part" | "face" if same => 20,
                    "lit" | "powered" | "facing" | "axis" | "open" | "age" | "power" if same => 4,
                    // Leaves that stay are written so by the number, not found by distance.
                    "distance" => 0,
                    "persistent" => i32::from((value == "true") == persistent) * 8,
                    _ => i32::from(same),
                }
            })
            .sum()
    };
    // Of equals the lowest number.
    entries.iter().max_by_key(|e| (score(e), std::cmp::Reverse(e.number))).map(|e| e.number)
}

/// What a block keeps in its block entity that 1.13 tells by the block:
/// changes `data`, the block entity in this era's form, or makes one.
fn block_entity_parts(era: Era, state: &BlockState, data: Option<Compound>) -> Option<Compound> {
    let path = state.name.strip_prefix("minecraft:").unwrap_or(&state.name);
    let new = |id: &str| {
        let mut c = Compound::new();
        c.insert("id", string(before::block_entity_id(era, id)));
        c
    };
    if let Some((kind, on_wall)) = skull(path) {
        let mut c = data.unwrap_or_else(|| new("minecraft:skull"));
        c.insert("SkullType", Tag::Byte(i8::try_from(kind).unwrap_or(0)));
        let turn = if on_wall { 0 } else { prop(state, "rotation") };
        c.insert("Rot", Tag::Byte(i8::try_from(turn).unwrap_or(0)));
        return Some(c);
    }
    if let Some((dye, what)) = dyed(path) {
        let dye = i32::try_from(dye).unwrap_or(0);
        match what {
            "bed" if era.since(12) => {
                let mut c = data.unwrap_or_else(|| new("minecraft:bed"));
                c.insert("color", Tag::Int(dye));
                return Some(c);
            }
            "bed" => return None,
            "banner" | "wall_banner" => {
                let mut c = data.unwrap_or_else(|| new("minecraft:banner"));
                // Counted from black.
                c.insert("Base", Tag::Int(15 - dye));
                return Some(c);
            }
            _ => {}
        }
    }
    if path == "flower_pot" || path.starts_with("potted_") {
        if !era.since(7) {
            return None;
        }
        let mut c = new("minecraft:flower_pot");
        let (item, data) = POTS.iter().find(|p| p.0 == path).map_or(("minecraft:air", 0), |p| (p.1, p.2));
        if era.since(8) {
            c.insert("Item", string(item));
        } else {
            c.insert("Item", Tag::Int(legacy::item_number(item).unwrap_or(0)));
        }
        c.insert("Data", Tag::Int(i32::try_from(data).unwrap_or(0)));
        return Some(c);
    }
    if path == "note_block" {
        let mut c = new("minecraft:noteblock");
        c.insert("note", Tag::Byte(i8::try_from(prop(state, "note")).unwrap_or(0)));
        if era.since(9) {
            c.insert("powered", Tag::Byte(i8::from(state.property("powered") == Some("true"))));
        }
        return Some(c);
    }
    data
}

// ----- Chunks

/// Where a block is in a section, and its half in a nibble array.
fn set_nibble(array: &mut [i8], i: usize, value: u16) {
    let byte = array[i >> 1].cast_unsigned();
    #[allow(clippy::cast_possible_truncation)] // Four bits.
    let value = (value & 15) as u8;
    array[i >> 1] = if i & 1 == 0 { byte & 0xf0 | value } else { byte & 15 | value << 4 }.cast_signed();
}

/// `original`, a chunk of before 1.13 as stored, with what `after` changed
/// of `then`, the same chunk flattened ([`legacy::flatten_chunk`]): blocks,
/// block entities, entities and biomes. What the world's Minecraft does not
/// have is left out and named in `report`. Its light and height map are
/// still those of `original`.
pub fn unflatten_chunk(
    original: &NamedTag,
    then: &Chunk,
    after: &Chunk,
    era: Era,
    report: &mut Report,
) -> Result<NamedTag, ChunkError> {
    let wrong = |reason: &str| ChunkError::Malformed { reason: reason.to_owned() };
    let mut doc = original.clone();
    let root = doc.tag.as_compound_mut().ok_or_else(|| wrong("the chunk is not a compound"))?;
    let Some(Tag::Compound(level)) = root.get_mut("Level") else {
        return Err(wrong("the chunk has no Level"));
    };

    // ----- Blocks: each that changed, by its number.
    let mut changed: BTreeMap<[i32; 3], BlockState> = BTreeMap::new();
    let mut numbers: HashMap<BlockState, Option<u16>> = HashMap::new();
    let mut sections: BTreeMap<i8, Compound> = BTreeMap::new();
    for s in level.get_list("Sections").map(List::items).unwrap_or_default() {
        if let Some(c) = s.as_compound()
            && let Some(y) = c.get_i64("Y").and_then(|y| i8::try_from(y).ok())
        {
            sections.insert(y, c.clone());
        }
    }
    let (cx, cz) = after.position();
    let air = BlockState::new("minecraft:air");
    for sy in 0..16i32 {
        let same = match (then.section(sy).map(|s| &s.blocks), after.section(sy).map(|s| &s.blocks)) {
            (a, b) if a == b => true,
            (None | Some(None), None | Some(None)) => true,
            _ => false,
        };
        if same {
            continue;
        }
        for i in 0..4096usize {
            let (x, y, z) = (i & 15, sy * 16 + i32::try_from(i >> 8).unwrap_or(0), (i >> 4) & 15);
            let was = then.block(x, y, z).unwrap_or(&air);
            let is = after.block(x, y, z).unwrap_or(&air);
            if was == is {
                continue;
            }
            let number = match numbers.get(is) {
                Some(n) => *n,
                None => {
                    let n = era.number(is);
                    numbers.insert(is.clone(), n);
                    n
                }
            };
            let Some(number) = number else {
                report.lose(format!("{} (Minecraft {} does not have it)", is.name, era.name()));
                continue;
            };
            if is.property("waterlogged") == Some("true") {
                report.lose("water in a block that is not whole");
            }
            let section = sections.entry(i8::try_from(sy).unwrap_or(0)).or_insert_with(|| {
                let mut c = Compound::new();
                c.insert("Y", Tag::Byte(i8::try_from(sy).unwrap_or(0)));
                c.insert("Blocks", Tag::ByteArray(vec![0; 4096]));
                c.insert("Data", Tag::ByteArray(vec![0; 2048]));
                c.insert("BlockLight", Tag::ByteArray(vec![0; 2048]));
                c.insert("SkyLight", Tag::ByteArray(vec![0; 2048]));
                c
            });
            if let Some(Tag::ByteArray(b)) = section.get_mut("Blocks")
                && b.len() == 4096
            {
                #[allow(clippy::cast_possible_truncation)] // Every number of 1.12 has 8 bits.
                {
                    b[i] = ((number >> 4) as u8).cast_signed();
                }
            }
            for (key, value) in [("Data", number), ("Add", 0)] {
                if let Some(Tag::ByteArray(b)) = section.get_mut(key)
                    && b.len() == 2048
                {
                    set_nibble(b, i, value);
                }
            }
            let at = |v: usize| i32::try_from(v).unwrap_or(0);
            changed.insert([cx * 16 + at(x), y, cz * 16 + at(z)], is.clone());
        }
    }
    level.insert("Sections", compounds(sections.into_values().map(Tag::Compound).collect()));

    // ----- Block entities: those unchanged as stored, the others in this era's form.
    let place = |c: &Compound| -> Option<[i32; 3]> {
        Some(
            [c.get_i64("x")?, c.get_i64("y")?, c.get_i64("z")?].map(|v| i32::try_from(v).unwrap_or(i32::MIN)),
        )
    };
    let by_place = |c: &Chunk| -> HashMap<[i32; 3], Compound> {
        c.block_entities().filter_map(|b| Some((b.position()?, b.nbt().clone()))).collect()
    };
    let (held, holds) = (by_place(then), by_place(after));
    let stored: Vec<Compound> = level
        .get_list("TileEntities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .cloned()
        .collect();
    let mut kept: Vec<Tag> = Vec::new();
    let mut settled: std::collections::HashSet<[i32; 3]> = std::collections::HashSet::new();
    for raw in stored {
        let Some(p) = place(&raw) else {
            kept.push(Tag::Compound(raw));
            continue;
        };
        if changed.contains_key(&p) || held.get(&p) != holds.get(&p) {
            continue;
        }
        settled.insert(p);
        kept.push(Tag::Compound(raw));
    }
    let local = |p: [i32; 3]| {
        let l = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        after.block(l(p[0]), p[1], l(p[2])).cloned()
    };
    let mut places: Vec<[i32; 3]> = changed.keys().copied().collect();
    places.extend(holds.keys().filter(|p| held.get(*p) != holds.get(*p) && !changed.contains_key(*p)));
    places.sort_unstable_by_key(|p| (p[1], p[2], p[0]));
    for p in places.into_iter().filter(|p| !settled.contains(p)) {
        let Some(state) = local(p) else { continue };
        if changed.contains_key(&p) && numbers.get(&state).is_some_and(Option::is_none) {
            continue;
        }
        let data = holds.get(&p).and_then(|c| {
            let mut c = c.clone();
            before::block_entity(&mut c, era, report).then_some(c)
        });
        if let Some(mut c) = block_entity_parts(era, &state, data) {
            for (key, v) in ["x", "y", "z"].into_iter().zip(p) {
                c.insert(key, Tag::Int(v));
            }
            kept.push(Tag::Compound(c));
        }
    }
    level.insert("TileEntities", compounds(kept));

    // ----- Entities: those unchanged as stored, in their place.
    let raw: Vec<Compound> = level
        .get_list("Entities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .cloned()
        .collect();
    let lived: Vec<Compound> = then.entities().map(|e| e.nbt().clone()).collect();
    let mut free = vec![true; lived.len().min(raw.len())];
    let mut entities = Vec::new();
    for e in after.entities() {
        let same = (0..free.len()).find(|&i| free[i] && lived[i] == *e.nbt());
        if let Some(i) = same {
            free[i] = false;
            entities.push(Tag::Compound(raw[i].clone()));
            continue;
        }
        let mut e = e.nbt().clone();
        if before::entity(&mut e, era, report) {
            entities.push(Tag::Compound(e));
        }
    }
    level.insert("Entities", compounds(entities));

    // ----- Biomes, bytes since 1.2.
    if let Some(biomes) = after.legacy_biomes()
        && then.legacy_biomes() != Some(biomes)
        && biomes.len() == 256
    {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // Numbers of before 1.13 are bytes.
        let bytes = biomes.iter().map(|&b| (b as u8).cast_signed()).collect();
        level.insert("Biomes", Tag::ByteArray(bytes));
    }
    Ok(doc)
}

fn compounds(items: Vec<Tag>) -> Tag {
    if items.is_empty() {
        return Tag::List(List::empty(TagKind::Compound));
    }
    Tag::List(List::from_items(items).unwrap_or_else(|_| List::empty(TagKind::Compound)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Era = Era(12);

    /// Every number 1.12 gives a block comes back from its 1.13 state as a
    /// number that flattens to the same state.
    #[test]
    fn an_era_knows_its_items_and_enchantments() {
        let era = |n: &str| Era::named(n).unwrap();
        for (id, since) in [
            ("minecraft:diamond_sword", 2),
            ("minecraft:quartz", 5),
            ("minecraft:lead", 6),
            ("minecraft:cooked_mutton", 8),
            ("minecraft:shield", 9),
            ("minecraft:totem_of_undying", 11),
            ("minecraft:red_bed", 2),
            ("minecraft:trident", 13),
        ] {
            for minor in 2..=12u8 {
                assert_eq!(era(&format!("1.{minor}")).has_item(id), minor >= since, "{id} in 1.{minor}");
            }
        }
        for (id, since) in [
            ("minecraft:sharpness", 2),
            ("minecraft:lure", 7),
            ("minecraft:mending", 9),
            ("minecraft:riptide", 13),
        ] {
            for minor in 2..=12u8 {
                assert_eq!(
                    era(&format!("1.{minor}")).has_enchantment(id),
                    minor >= since,
                    "{id} in 1.{minor}"
                );
            }
        }
        assert!(Era::named("1.13").is_none() && Era::named("1.1").is_none());
    }

    #[test]
    fn every_block_number_comes_back() {
        let flat = |number: u16| {
            let mut none = Vec::new();
            let one =
                LegacyBox { size: [1, 1, 1], ids: &[number], block_entities: &mut none, converted: false };
            legacy::flatten_blocks(one, &mut Report::default()).state(0).unwrap_or_default().to_owned()
        };
        let mut wrong = Vec::new();
        for (name, entries) in table() {
            for e in entries {
                let state = BlockState { name: name.as_str().into(), properties: e.properties.clone() };
                let Some(back) = by_table(&state) else { continue };
                // The upper half of a plant is one number for all; a door's has no use for these bits.
                let door = name.ends_with("_door") && e.number & 12 == 12;
                if flat(back) != flat(e.number) && back != (175 << 4 | 8) && !door {
                    wrong.push(format!(
                        "{}:{} {state} -> {}:{}",
                        e.number >> 4,
                        e.number & 15,
                        back >> 4,
                        back & 15
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// 1.9 to 1.12 load a number they do not write as air.
    #[test]
    fn only_numbers_the_game_writes() {
        let written = written_numbers();
        for state in NOW.blocks() {
            let n = NOW.number(&state).unwrap();
            assert!(written[usize::from(n >> 4)] >> (n & 15) & 1 == 1, "{state} is {}:{}", n >> 4, n & 15);
        }
        assert_eq!(NOW.number(&"minecraft:chest[facing=north]".parse().unwrap()), Some(54 << 4 | 2));
    }

    #[test]
    fn blocks_find_their_numbers() {
        let n = |s: &str| NOW.number(&s.parse().unwrap()).map(|n| (n >> 4, n & 15));
        assert_eq!(n("minecraft:red_wool"), Some((35, 14)));
        assert_eq!(n("minecraft:grass_block[snowy=true]"), Some((2, 0)));
        assert_eq!(
            n("minecraft:oak_stairs[facing=south,half=top,shape=inner_left,waterlogged=true]"),
            Some((53, 6))
        );
        assert_eq!(
            n("minecraft:oak_fence[east=true,north=true,south=false,waterlogged=false,west=true]"),
            Some((85, 0))
        );
        assert_eq!(
            n("minecraft:oak_door[facing=south,half=lower,hinge=right,open=true,powered=false]"),
            Some((64, 5))
        );
        assert_eq!(
            n("minecraft:oak_door[facing=south,half=upper,hinge=right,open=true,powered=true]"),
            Some((64, 11))
        );
        assert_eq!(n("minecraft:peony[half=upper]"), Some((175, 8)));
        assert_eq!(n("minecraft:oak_leaves[distance=3,persistent=true]"), Some((18, 4)));
        assert_eq!(n("minecraft:oak_leaves[distance=3,persistent=false]"), Some((18, 0)));
        assert_eq!(n("minecraft:water[level=0]"), Some((9, 0)));
        assert_eq!(n("minecraft:water[level=3]"), Some((8, 3)));
        assert_eq!(n("minecraft:creeper_wall_head[facing=east]"), Some((144, 5)));
        assert_eq!(n("minecraft:light_blue_wall_banner[facing=south]"), Some((177, 3)));
        assert_eq!(n("minecraft:furnace[facing=east,lit=true]"), Some((62, 5)));
        assert_eq!(n("minecraft:redstone_lamp[lit=true]"), Some((124, 0)));
        assert_eq!(n("minecraft:kelp_plant"), None);
        assert_eq!(Era(8).number(&"minecraft:purpur_block".parse().unwrap()), None, "1.9 brought it");
        assert_eq!(Era(6).number(&"minecraft:red_stained_glass".parse().unwrap()), None);
        assert_eq!(
            Era(8).number(&"minecraft:blue_bed[facing=north,occupied=false,part=foot]".parse().unwrap()),
            None
        );
        assert!(Era(7).has_block("minecraft:red_stained_glass") && !Era(7).has_block("minecraft:granite"));
    }
}
