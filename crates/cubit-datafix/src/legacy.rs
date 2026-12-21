//! Data from before the flattening (Minecraft 1.12 and earlier: numeric
//! block ids with a metadata nibble, items with a damage value) brought into
//! the form of 1.13.2, as the game's own DataFixer brings a chunk saved by
//! 1.12.2 when 1.13 opens it. From there [`crate::block_entity`],
//! [`crate::entity`] and [`crate::item`] take it to any later version.
//!
//! The tables are the game's (`data/flattening.txt`, read out of its
//! DataFixer classes by `tools/registry/legacy.mjs`); the logic follows its
//! fixes, in their order, from 1.12.2 to 1.13.2 (data versions 1343 to
//! 1631): the block flattening with what it settles from block entities and
//! the blocks above and below (`ChunkPalettedStorageFix`), item flattening,
//! map ids, spawn eggs, colours inverted on banners and wolves, entity
//! block states, item frame facing, names as text components, painting
//! names, the colourless shulker, renames, enchantment names, leaves'
//! `persistent` and `distance` (`LeavesFix`) and trapped chests' block
//! entities. `tools/gate/legacy.mjs` checks the result against the game's
//! own upgrade of a world 1.12.2 made.
//!
//! A box of blocks is flattened as the game flattens a chunk: what it
//! settles from neighbours looks only up and down, and leaves' distances
//! are counted inside the box, as the game counts them inside a chunk. Block
//! ids above 255 (blocks of mods) have no 1.13 form and become air, named in
//! the report.
//!
//! [`readable_chunk`] reads a chunk a 1.12 world stores as 1.13.2 has it
//! after that upgrade, so the rest of Cubit reads it as any other; the
//! world on disk is not changed by it. Shapes the game settles only later,
//! when it updates a block (fences that join, the corners of stairs), are as
//! the upgrade leaves them, as they are in 1.13.2 itself. A chunk 1.12 had
//! not lit yet (`LightPopulated` 0) the game empties and makes anew; Cubit
//! shows what 1.12 kept there. `tools/gate/flatten.mjs` compares every
//! chunk with the 1.13.2 server's own upgrade.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use cubit_chunk::{BlockState, Chunk, ChunkError, PalettedContainer};
use cubit_nbt::{Compound, List, NamedTag, Tag, TagKind};

use crate::{Report, old};

/// The data version the flattened data is in: 1.13.2's.
pub const FLATTENED: i32 = 1631;
/// The release of [`FLATTENED`].
pub const FLATTENED_VERSION: &str = "1.13.2";

const TABLES: &str = include_str!("../data/flattening.txt");

/// What the game's own placeholder for a skull says until its block
/// entity decides the block; air where it has none.
const FILTER_ME: &str = "%%FILTER_ME%%";

/// Renames between 1.12.2 and 1.13.2 the game writes inline in its fixer
/// list (1474 colourless shulker boxes, 1475 flowing liquids, 1490 melons):
/// blocks, then items.
const BLOCK_RENAMES: [(&str, &str); 4] = [
    ("minecraft:purple_shulker_box", "minecraft:shulker_box"),
    ("minecraft:flowing_water", "minecraft:water"),
    ("minecraft:flowing_lava", "minecraft:lava"),
    ("minecraft:melon_block", "minecraft:melon"),
];
pub(crate) const ITEM_RENAMES_1474: [(&str, &str); 1] =
    [("minecraft:purple_shulker_box", "minecraft:shulker_box")];
pub(crate) const ITEM_RENAMES_1490: [(&str, &str); 3] = [
    ("minecraft:melon_block", "minecraft:melon"),
    ("minecraft:melon", "minecraft:melon_slice"),
    ("minecraft:speckled_melon", "minecraft:glistering_melon_slice"),
];

#[derive(Default)]
pub(crate) struct Tables {
    pub(crate) blocks: Vec<&'static str>,
    pub(crate) fix: HashSet<u16>,
    pub(crate) single: HashMap<&'static str, &'static str>,
    pub(crate) maps: HashMap<(&'static str, &'static str), &'static str>,
    pub(crate) items: HashMap<i64, &'static str>,
    pub(crate) flatten: HashMap<&'static str, &'static str>,
    pub(crate) ids: HashSet<&'static str>,
    pub(crate) damage: HashSet<&'static str>,
    pub(crate) entities: HashMap<&'static str, &'static str>,
    pub(crate) block_entities: HashMap<&'static str, &'static str>,
    pub(crate) spawn_eggs: HashMap<&'static str, &'static str>,
    pub(crate) enchantments: HashMap<i64, &'static str>,
    pub(crate) paintings: HashMap<&'static str, &'static str>,
    pub(crate) falling: HashMap<&'static str, i64>,
    pub(crate) nameable: HashSet<&'static str>,
    pub(crate) rename_entity: HashMap<&'static str, &'static str>,
    pub(crate) rename_block: HashMap<&'static str, &'static str>,
    pub(crate) rename_item: HashMap<&'static str, &'static str>,
}

pub(crate) fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tables { blocks: vec!["minecraft:air"; 4096], ..Tables::default() };
        for line in TABLES.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let f: Vec<&'static str> = line.split('\t').collect();
            let num = |s: &str| s.parse::<i64>().ok();
            match f.as_slice() {
                ["block", n, s] => {
                    if let Some(i) = num(n).and_then(|n| usize::try_from(n).ok()).filter(|&i| i < 4096) {
                        t.blocks[i] = s;
                    }
                }
                ["fix", n] => {
                    if let Some(n) = num(n).and_then(|n| u16::try_from(n).ok()) {
                        t.fix.insert(n);
                    }
                }
                ["single", k, s] => _ = t.single.insert(k, s),
                ["map", m, k, s] => _ = t.maps.insert((m, k), s),
                ["item", n, s] => _ = num(n).map(|n| t.items.insert(n, s)),
                ["flatten", k, s] => _ = t.flatten.insert(k, s),
                ["ids", s] => _ = t.ids.insert(s),
                ["damage", s] => _ = t.damage.insert(s),
                ["entity", k, s] => _ = t.entities.insert(k, s),
                ["blockentity", k, s] => _ = t.block_entities.insert(k, s),
                ["spawnegg", k, s] => _ = t.spawn_eggs.insert(k, s),
                ["enchantment", n, s] => _ = num(n).map(|n| t.enchantments.insert(n, s)),
                ["painting", k, s] => _ = t.paintings.insert(k, s),
                ["fallingblock", k, n] => _ = num(n).map(|n| t.falling.insert(k, n)),
                ["nameable", s] => _ = t.nameable.insert(s),
                ["renameentity", k, s] => _ = t.rename_entity.insert(k, s),
                ["renameblock", k, s] => _ = t.rename_block.insert(k, s),
                ["renameitem", k, s] => _ = t.rename_item.insert(k, s),
                _ => {}
            }
        }
        t
    })
}

// ----- States as text

/// A state `minecraft:name[key=value,...]` taken apart.
fn parts(state: &str) -> (&str, Vec<(&str, &str)>) {
    match state.split_once('[') {
        None => (state, Vec::new()),
        Some((name, rest)) => {
            (name, rest.trim_end_matches(']').split(',').filter_map(|p| p.split_once('=')).collect())
        }
    }
}

fn name_of(state: &str) -> &str {
    parts(state).0
}

fn property<'a>(state: &'a str, key: &str) -> &'a str {
    parts(state).1.into_iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

fn join(name: &str, props: &[(&str, &str)]) -> String {
    if props.is_empty() {
        return name.to_owned();
    }
    let mut props = props.to_vec();
    props.sort_unstable();
    format!("{name}[{}]", props.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","))
}

// ----- Blocks

/// A box of legacy blocks with what they hold.
#[derive(Debug)]
pub struct LegacyBox<'a> {
    pub size: [u32; 3],
    /// `id << 4 | metadata` per position, y then z then x (x fastest).
    pub ids: &'a [u16],
    /// Block entities by their position from the box's lowest corner, as
    /// the old game wrote them; flattened in place (some are consumed by
    /// the block they decide, as the game does).
    pub block_entities: &'a mut Vec<([i32; 3], Compound)>,
    /// Whether the blocks are as a Minecraft before 1.2 stored them, whose
    /// doors kept nothing of their hinge in the upper half.
    pub converted: bool,
}

/// The 1.13.2 states of a box: each position's index into `palette`, the
/// states as `minecraft:name[...]`, each kind once. A box of millions of
/// blocks holds a few hundred kinds, so whatever a state decides alone is
/// worked out once per kind and not once per block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flattened {
    pub palette: Vec<String>,
    /// Per position, y then z then x (x fastest), as [`LegacyBox::ids`].
    pub indices: Vec<u32>,
}

impl Flattened {
    /// The state at position `i`.
    #[must_use]
    pub fn state(&self, i: usize) -> Option<&str> {
        let p = *self.indices.get(i)?;
        self.palette.get(p as usize).map(String::as_str)
    }

    /// Every position's state, in order.
    #[must_use]
    pub fn states(&self) -> Vec<String> {
        self.indices.iter().map(|&p| self.palette[p as usize].clone()).collect()
    }

    /// The index of `state`, added to the palette when new.
    fn intern(&mut self, seen: &mut HashMap<String, u32>, state: &str) -> u32 {
        if let Some(&i) = seen.get(state) {
            return i;
        }
        let i = u32::try_from(self.palette.len()).unwrap_or(u32::MAX);
        self.palette.push(state.to_owned());
        seen.insert(state.to_owned(), i);
        i
    }

    /// Changes every state `change` names a new one for, kind by kind; kinds
    /// that become the same are joined.
    fn map(&mut self, change: impl Fn(&str) -> Option<String>) {
        let mut palette: Vec<String> = Vec::with_capacity(self.palette.len());
        let mut seen: HashMap<String, u32> = HashMap::with_capacity(self.palette.len());
        let remap: Vec<u32> = std::mem::take(&mut self.palette)
            .into_iter()
            .map(|s| {
                let s = change(&s).unwrap_or(s);
                *seen.entry(s).or_insert_with_key(|s| {
                    palette.push(s.clone());
                    u32::try_from(palette.len() - 1).unwrap_or(u32::MAX)
                })
            })
            .collect();
        self.palette = palette;
        for p in &mut self.indices {
            *p = remap[*p as usize];
        }
    }
}

/// The 1.13.2 state of each position of the box ([`Flattened`]).
pub fn flatten_blocks(b: LegacyBox<'_>, report: &mut Report) -> Flattened {
    let t = tables();
    let [sx, sy, sz] = b.size.map(|v| v as usize);
    let index = |x: usize, y: usize, z: usize| (y * sz + z) * sx + x;
    let mut flat = Flattened::default();
    let mut seen: HashMap<String, u32> = HashMap::new();
    // Each legacy id's state, looked up once: ids are `id << 4 | metadata`, at most 16 bits.
    let mut by_id: Vec<Option<u32>> = vec![None; 1 << 16];
    let mut unknown: HashMap<u16, u64> = HashMap::new();
    flat.indices = Vec::with_capacity(b.ids.len());
    for &id in b.ids {
        let p = match by_id[usize::from(id)] {
            Some(p) => p,
            None => {
                let state = t.blocks.get(usize::from(id)).copied().unwrap_or("minecraft:air");
                let p = flat.intern(&mut seen, state);
                by_id[usize::from(id)] = Some(p);
                p
            }
        };
        if t.blocks.get(usize::from(id)).is_none() {
            *unknown.entry(id >> 4).or_default() += 1;
        }
        flat.indices.push(p);
    }
    for (id, n) in unknown {
        *report.lost.entry(format!("block id {id} (a mod's)")).or_default() += n;
    }
    let mut at: HashMap<[i32; 3], usize> =
        b.block_entities.iter().enumerate().map(|(i, (p, _))| (*p, i)).collect();
    let mut removed: HashSet<usize> = HashSet::new();
    let local = |i: usize| -> [usize; 3] {
        let (y, rest) = (i / (sx * sz), i % (sx * sz));
        [rest % sx, y, rest / sx]
    };
    let pos = |i: usize| -> [i32; 3] { local(i).map(|v| i32::try_from(v).unwrap_or(0)) };
    let above = |i: usize| -> Option<usize> {
        let [x, y, z] = local(i);
        (y + 1 < sy).then(|| index(x, y + 1, z))
    };
    let below = |i: usize| -> Option<usize> {
        let [x, y, z] = local(i);
        (y > 0).then(|| index(x, y - 1, z))
    };
    let single = |k: &str| t.single.get(k).copied().unwrap_or("minecraft:air").to_owned();
    let map = |m: &str, k: &str| t.maps.get(&(m, k)).map(|s| (*s).to_owned());
    // The state at a position, owned, as the fixes below change states as they go.
    let state = |flat: &Flattened, i: usize| flat.state(i).unwrap_or("minecraft:air").to_owned();
    // Fixed in the game's order: section by section from the bottom, each by block id.
    let mut order: Vec<usize> = (0..b.ids.len()).filter(|&i| t.fix.contains(&(b.ids[i] >> 4))).collect();
    order.sort_by_key(|&i| (pos(i)[1] / 16, b.ids[i] >> 4, i));
    for i in order {
        let id = b.ids[i] >> 4;
        let entity = at.get(&pos(i)).copied().filter(|e| !removed.contains(e));
        let int = |e: Option<usize>, key: &str, default: i64, entities: &Vec<([i32; 3], Compound)>| {
            e.and_then(|e| entities[e].1.get_i64(key)).unwrap_or(default)
        };
        let here = state(&flat, i);
        let up_name =
            above(i).map_or_else(|| "minecraft:air".to_owned(), |a| name_of(&state(&flat, a)).to_owned());
        let down_name =
            below(i).map_or_else(|| "minecraft:air".to_owned(), |d| name_of(&state(&flat, d)).to_owned());
        let mut set = |flat: &mut Flattened, at: usize, s: &str| {
            let p = flat.intern(&mut seen, s);
            flat.indices[at] = p;
        };
        match id {
            2 | 3 | 110 => {
                let (block, snowy) = match id {
                    2 => ("minecraft:grass_block", "SNOWY_GRASS"),
                    3 => ("minecraft:podzol", "SNOWY_PODZOL"),
                    _ => ("minecraft:mycelium", "SNOWY_MYCELIUM"),
                };
                if name_of(&here) == block
                    && matches!(up_name.as_str(), "minecraft:snow" | "minecraft:snow_layer")
                {
                    set(&mut flat, i, &single(snowy));
                }
            }
            25 => {
                if let Some(e) = entity {
                    let powered = int(Some(e), "powered", 0, b.block_entities) != 0;
                    let note = int(Some(e), "note", 0, b.block_entities).clamp(0, 24);
                    removed.insert(e);
                    let s = map("NOTE_BLOCK_MAP", &format!("{powered}{note}"))
                        .unwrap_or_else(|| map("NOTE_BLOCK_MAP", "false0").unwrap_or_default());
                    set(&mut flat, i, &s);
                }
            }
            26 => {
                let colour = int(entity, "color", 0, b.block_entities);
                if entity.is_some() && colour != 14 && (0..16).contains(&colour) {
                    let key = format!(
                        "{}{}{}{colour}",
                        property(&here, "facing"),
                        property(&here, "occupied"),
                        property(&here, "part")
                    );
                    if let Some(m) = map("BED_BLOCK_MAP", &key) {
                        set(&mut flat, i, &m);
                    }
                }
            }
            176 | 177 => {
                let colour = int(entity, "Base", 0, b.block_entities);
                if entity.is_some() && colour != 15 && (0..16).contains(&colour) {
                    let side = property(&here, if id == 176 { "rotation" } else { "facing" });
                    if let Some(m) = map("BANNER_BLOCK_MAP", &format!("{side}_{colour}")) {
                        set(&mut flat, i, &m);
                    }
                }
            }
            64 | 71 | 193..=197 => {
                let name = name_of(&here);
                if name.ends_with("_door")
                    && property(&here, "half") == "lower"
                    && let Some(a) = above(i).filter(|&a| name_of(&state(&flat, a)) == name)
                {
                    let up = state(&flat, a);
                    let (facing, open) = (property(&here, "facing"), property(&here, "open"));
                    let (hinge, powered) = if b.converted {
                        ("left", "false")
                    } else {
                        (property(&up, "hinge"), property(&up, "powered"))
                    };
                    if let Some(m) = map("DOOR_MAP", &format!("{name}{facing}lower{hinge}{open}{powered}")) {
                        set(&mut flat, i, &m);
                    }
                    if let Some(m) = map("DOOR_MAP", &format!("{name}{facing}upper{hinge}{open}{powered}")) {
                        set(&mut flat, a, &m);
                    }
                }
            }
            86 => {
                if name_of(&here) == "minecraft:carved_pumpkin"
                    && matches!(down_name.as_str(), "minecraft:grass_block" | "minecraft:dirt")
                {
                    set(&mut flat, i, &single("PUMPKIN"));
                }
            }
            140 => {
                if let Some(e) = entity {
                    let c = &b.block_entities[e].1;
                    let item = c.get_str("Item").unwrap_or("");
                    let key = format!("{item}{}", c.get_i64("Data").unwrap_or(0));
                    removed.insert(e);
                    let s = map("FLOWER_POT_MAP", &key)
                        .unwrap_or_else(|| map("FLOWER_POT_MAP", "minecraft:air0").unwrap_or_default());
                    set(&mut flat, i, &s);
                }
            }
            144 => {
                if let Some(e) = entity {
                    let c = &b.block_entities[e].1;
                    let kind = c.get_i64("SkullType").unwrap_or(0);
                    let facing = property(&here, "facing");
                    let key = if facing == "up" || facing == "down" {
                        format!("{kind}{}", c.get_i64("Rot").unwrap_or(0))
                    } else {
                        format!("{kind}{facing}")
                    };
                    let s = map("SKULL_MAP", &key)
                        .unwrap_or_else(|| map("SKULL_MAP", "0north").unwrap_or_default());
                    set(&mut flat, i, &s);
                }
            }
            175 if property(&here, "half") == "upper" => {
                let upper = match down_name.as_str() {
                    "minecraft:sunflower" => Some("UPPER_SUNFLOWER"),
                    "minecraft:lilac" => Some("UPPER_LILAC"),
                    "minecraft:tall_grass" => Some("UPPER_TALL_GRASS"),
                    "minecraft:large_fern" => Some("UPPER_LARGE_FERN"),
                    "minecraft:rose_bush" => Some("UPPER_ROSE_BUSH"),
                    "minecraft:peony" => Some("UPPER_PEONY"),
                    _ => None,
                };
                if let Some(u) = upper {
                    set(&mut flat, i, &single(u));
                }
            }
            _ => {}
        }
    }
    // A skull its block entity did not decide is air, as the game writes it.
    flat.map(|s| (name_of(s) == FILTER_ME).then(|| "minecraft:air".to_owned()));
    // Block entities the flattening consumed, and those 1.13 has none for (1451).
    let mut kept = Vec::new();
    for (n, (p, c)) in std::mem::take(b.block_entities).into_iter().enumerate() {
        let id =
            c.get_str("id").map(|id| t.block_entities.get(id).copied().unwrap_or(id)).unwrap_or_default();
        if removed.contains(&n) || matches!(id, "minecraft:noteblock" | "minecraft:flower_pot") {
            continue;
        }
        kept.push((p, c));
    }
    at.clear();
    *b.block_entities = kept;
    // Renames (1474, 1475, 1490), leaves (1496), then the renamening (1510).
    flat.map(|s| {
        let (name, props) = parts(s);
        BLOCK_RENAMES.iter().find(|(from, _)| *from == name).map(|(_, to)| join(to, &props))
    });
    leaves(&mut flat, b.size);
    flat.map(|s| {
        let (name, props) = parts(s);
        t.rename_block.get(name).map(|to| join(to, &props))
    });
    flat
}

/// The six kinds of wood 1.12 has.
const WOODS: [&str; 6] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];

fn is_log(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    let wood = |w: &str| WOODS.contains(&w);
    path.strip_suffix("_log").is_some_and(|w| wood(w) || w.strip_prefix("stripped_").is_some_and(wood))
        || path.strip_suffix("_bark").is_some_and(wood)
}

fn is_leaves(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    path.strip_suffix("_leaves").is_some_and(|w| WOODS.contains(&w))
}

/// Leaves as 1.13 keeps them (`LeavesFix`): `persistent` where they did not
/// decay, and `distance` from the nearest log through leaves, 7 at most.
fn leaves(flat: &mut Flattened, size: [u32; 3]) {
    let [sx, sy, sz] = size.map(|v| v as usize);
    let logs: Vec<bool> = flat.palette.iter().map(|s| is_log(name_of(s))).collect();
    let leafy: Vec<bool> = flat.palette.iter().map(|s| is_leaves(name_of(s))).collect();
    if !leafy.contains(&true) {
        return;
    }
    let mut distance: Vec<u8> = vec![u8::MAX; flat.indices.len()];
    let mut front: Vec<usize> = Vec::new();
    for (i, &p) in flat.indices.iter().enumerate() {
        if logs[p as usize] {
            front.push(i);
            distance[i] = 0;
        } else if leafy[p as usize] {
            distance[i] = 7;
        }
    }
    for d in 1..7u8 {
        let mut next = Vec::new();
        for &i in &front {
            let (y, rest) = (i / (sx * sz), i % (sx * sz));
            let (z, x) = (rest / sx, rest % sx);
            let mut near = [None; 6];
            near[0] = (x > 0).then(|| i - 1);
            near[1] = (x + 1 < sx).then(|| i + 1);
            near[2] = (z > 0).then(|| i - sx);
            near[3] = (z + 1 < sz).then(|| i + sx);
            near[4] = (y > 0).then(|| i - sx * sz);
            near[5] = (y + 1 < sy).then(|| i + sx * sz);
            for n in near.into_iter().flatten() {
                if distance[n] != u8::MAX && distance[n] > d && leafy[flat.indices[n] as usize] {
                    distance[n] = d;
                    next.push(n);
                }
            }
        }
        front = next;
    }
    // Each kind of leaves at each distance becomes one state.
    let mut seen: HashMap<String, u32> = flat
        .palette
        .iter()
        .enumerate()
        .map(|(i, s)| (s.clone(), u32::try_from(i).unwrap_or(u32::MAX)))
        .collect();
    let mut made: HashMap<(u32, u8), u32> = HashMap::new();
    for i in 0..flat.indices.len() {
        let p = flat.indices[i];
        if !leafy[p as usize] {
            continue;
        }
        let key = (p, distance[i]);
        let to = if let Some(&to) = made.get(&key) {
            to
        } else {
            let s = &flat.palette[p as usize];
            let persistent = property(s, "decayable") == "false";
            let state = join(
                name_of(s),
                &[
                    ("distance", &distance[i].to_string()),
                    ("persistent", if persistent { "true" } else { "false" }),
                ],
            );
            let to = flat.intern(&mut seen, &state);
            made.insert(key, to);
            to
        };
        flat.indices[i] = to;
    }
}

// ----- Chunks

/// A block chunk as Cubit reads it: one of 1.13 on as stored, an older one
/// flattened as 1.13.2's upgrade leaves it ([`flatten_chunk`]).
pub fn readable_chunk(doc: NamedTag) -> Result<Chunk, ChunkError> {
    match doc.tag.as_compound().and_then(|c| c.get("DataVersion")) {
        Some(Tag::Int(v)) if *v < cubit_chunk::FLATTENING => flatten_chunk(&doc, &mut Report::default()),
        // Minecraft 1.8 and older wrote no data version.
        None => flatten_chunk(&doc, &mut Report::default()),
        _ => Chunk::from_nbt(doc),
    }
}

/// A chunk a Minecraft before 1.13 saved, in 1.13.2's form: what it holds
/// first in 1.12's ([`crate::old`]), then each section's numeric blocks as
/// the game's `ChunkPalettedStorageFix` flattens them with the block
/// entities and the blocks above and below, leaves as `LeavesFix` counts
/// them in the chunk, block entities and entities in their 1.13.2 form, and
/// the biomes as numbers. Light, ticks and the other tags are kept. The
/// chunk is for reading ([`Chunk::for_reading`]): Cubit writes no such chunk.
pub fn flatten_chunk(doc: &NamedTag, report: &mut Report) -> Result<Chunk, ChunkError> {
    let wrong = |reason: String| ChunkError::Malformed { reason };
    let root = doc.tag.as_compound().ok_or_else(|| wrong("the chunk is not a compound".to_owned()))?;
    let version = root.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
    let level = root.get_compound("Level").ok_or_else(|| wrong("the chunk has no Level".to_owned()))?;
    let layered = old::layered(level);
    let level = layered.as_ref().unwrap_or(level);
    let at = |key: &str| {
        level
            .get_i64(key)
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| wrong(format!("the chunk has no {key}")))
    };
    let (cx, cz) = (at("xPos")?, at("zPos")?);
    let sections: Vec<&Compound> = level
        .get_list("Sections")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .collect();
    let height = sections
        .iter()
        .filter_map(|s| s.get_i64("Y"))
        .filter(|y| (0..16).contains(y))
        .max()
        .map_or(0, |y| y + 1);
    let size = [16, u32::try_from(height * 16).unwrap_or(0), 16];
    // Every block of the box from y 0 to the top section, as `id << 4 | metadata`; sections not stored are air.
    let mut ids = vec![0u16; 256 * usize::try_from(height * 16).unwrap_or(0)];
    #[allow(clippy::cast_sign_loss)] // Bytes read as unsigned, as the game stores them.
    for s in &sections {
        let Some(y) = s.get_i64("Y").and_then(|y| usize::try_from(y).ok()).filter(|y| *y < 16) else {
            continue;
        };
        let bytes = |key: &str| match s.get(key) {
            Some(Tag::ByteArray(b)) => Some(b.as_slice()),
            _ => None,
        };
        let (Some(blocks), Some(data)) = (bytes("Blocks"), bytes("Data")) else { continue };
        if blocks.len() != 4096 || data.len() != 2048 {
            return Err(wrong(format!("section {y} does not hold 4096 blocks")));
        }
        let add = bytes("Add").filter(|a| a.len() == 2048);
        let nibble =
            |a: &[i8], i: usize| if i & 1 == 0 { a[i >> 1] as u8 & 15 } else { a[i >> 1] as u8 >> 4 };
        for i in 0..4096 {
            let high = add.map_or(0, |a| nibble(a, i));
            ids[y * 4096 + i] =
                (u16::from(high) << 8 | u16::from(blocks[i] as u8)) << 4 | u16::from(nibble(data, i));
        }
    }
    let origin = [cx * 16, 0, cz * 16];
    let mut block_entities: Vec<([i32; 3], Compound)> = level
        .get_list("TileEntities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(|c| {
            let p = [c.get_i64("x")?, c.get_i64("y")?, c.get_i64("z")?]
                .map(|v| i32::try_from(v).unwrap_or(i32::MIN));
            let mut c = c.clone();
            old::block_entity(&mut c, version);
            Some(([p[0] - origin[0], p[1], p[2] - origin[2]], c))
        })
        .collect();
    if version < old::LAST {
        red_beds(&ids, origin, &mut block_entities);
    }
    // The game marks a chunk it brought out of the form of before 1.2, until it saves it again.
    let converted = layered.is_some() || level.get_i64("convertedFromAlphaFormat").unwrap_or(0) != 0;
    let blocks =
        flatten_blocks(LegacyBox { size, ids: &ids, block_entities: &mut block_entities, converted }, report);
    let state_at = |p: [i32; 3]| -> Option<&str> {
        let [x, y, z] = p.map(|v| usize::try_from(v).ok());
        let (x, y, z) = (x.filter(|x| *x < 16)?, y?, z.filter(|z| *z < 16)?);
        blocks.state((y * 16 + z) * 16 + x)
    };
    let tile_entities: Vec<Tag> = block_entities
        .into_iter()
        .map(|(p, mut c)| {
            block_entity(&mut c, state_at(p), report);
            Tag::Compound(c)
        })
        .collect();
    let entities: Vec<Tag> = level
        .get_list("Entities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .map(|e| {
            let mut e = e.clone();
            old::entity(&mut e, version);
            entity(&mut e, report);
            Tag::Compound(e)
        })
        .collect();

    // 1.13.2's document: the tags kept, the sections with their light only (their blocks come next).
    let mut flat = Compound::new();
    for (key, value) in level.iter() {
        if !matches!(key.as_str(), Some("Sections" | "TileEntities" | "Entities" | "Biomes" | "HeightMap")) {
            flat.insert(key.clone(), value.clone());
        }
    }
    let lit: Vec<Tag> = sections
        .iter()
        .filter(|s| s.get_i64("Y").is_some_and(|y| (0..16).contains(&y)))
        .map(|s| {
            let mut c = Compound::new();
            for key in ["Y", "BlockLight", "SkyLight"] {
                if let Some(v) = s.get(key) {
                    c.insert(key, v.clone());
                }
            }
            Tag::Compound(c)
        })
        .collect();
    let compounds = |items: Vec<Tag>| {
        if items.is_empty() {
            Ok(List::empty(TagKind::Compound))
        } else {
            List::from_items(items).map_err(|e| wrong(e.to_string()))
        }
    };
    flat.insert("Sections", Tag::List(compounds(lit)?));
    #[allow(clippy::cast_sign_loss)] // Biome ids are stored as unsigned bytes.
    if let Some(Tag::ByteArray(b)) = level.get("Biomes") {
        flat.insert("Biomes", Tag::IntArray(b.iter().map(|&v| i32::from(v as u8)).collect()));
    }
    for (key, list) in [("TileEntities", tile_entities), ("Entities", entities)] {
        flat.insert(key, Tag::List(compounds(list)?));
    }
    let mut top = Compound::new();
    top.insert("DataVersion", Tag::Int(FLATTENED));
    top.insert("Level", Tag::Compound(flat));
    let mut chunk = Chunk::from_nbt(NamedTag::new(Tag::Compound(top)))?;
    for sy in 0..i32::try_from(height).unwrap_or(0) {
        let from = usize::try_from(sy).unwrap_or(0) * 4096;
        let section = &blocks.indices[from..from + 4096];
        if section.iter().all(|&p| blocks.palette[p as usize] == "minecraft:air") && !lit_has(&sections, sy) {
            continue;
        }
        let mut palette: Vec<BlockState> = Vec::new();
        let mut seen: HashMap<&str, u16> = HashMap::new();
        let mut indices = Vec::with_capacity(4096);
        for &p in section {
            let s = &blocks.palette[p as usize];
            let i = match seen.get(s.as_str()) {
                Some(&i) => i,
                None => {
                    palette.push(s.parse().map_err(|e| wrong(format!("{s}: {e}")))?);
                    let i = u16::try_from(palette.len() - 1).unwrap_or(u16::MAX);
                    seen.insert(s, i);
                    i
                }
            };
            indices.push(i);
        }
        *chunk.blocks_mut(sy * 16)? = PalettedContainer::from_parts(palette, indices)?;
    }
    Ok(chunk.for_reading())
}

/// 1125: each bed block of before 1.12 has a block entity, for its colour since.
fn red_beds(ids: &[u16], origin: [i32; 3], block_entities: &mut Vec<([i32; 3], Compound)>) {
    let known: HashSet<[i32; 3]> = block_entities.iter().map(|(p, _)| *p).collect();
    for (i, _) in ids.iter().enumerate().filter(|(_, id)| **id >> 4 == 26) {
        let p = [i & 15, i >> 8, (i >> 4) & 15].map(|v| i32::try_from(v).unwrap_or(0));
        if !known.contains(&p) {
            block_entities.push((p, old::red_bed([p[0] + origin[0], p[1], p[2] + origin[2]])));
        }
    }
}

/// The number of an item before 1.8, as [`crate::numeric`] writes one.
pub(crate) fn item_number(name: &str) -> Option<i32> {
    crate::before::item_number(name).and_then(|n| i32::try_from(n).ok())
}

/// The name 1.8 gave an item known by number before.
pub(crate) fn item_by_number(id: i64) -> Option<&'static str> {
    tables().items.get(&id).copied()
}

/// Whether the chunk stores section `sy`.
fn lit_has(sections: &[&Compound], sy: i32) -> bool {
    sections.iter().any(|s| s.get_i64("Y") == Some(i64::from(sy)))
}

// ----- Block entities, entities, items

fn text_component(name: &str) -> Tag {
    let json = cubit_json::Json::Object(vec![("text".to_owned(), cubit_json::Json::String(name.to_owned()))]);
    Tag::String(json.to_string().as_str().into())
}

fn block_state_compound(id: i64) -> Option<Tag> {
    let t = tables();
    let s = t.blocks.get(usize::try_from(id).ok()?)?;
    let (name, props) = parts(s);
    if name == FILTER_ME {
        return None;
    }
    // Named as the blocks of a chunk are (1474 to 1510).
    let name = BLOCK_RENAMES.iter().find(|(from, _)| *from == name).map_or(name, |(_, to)| to);
    let name = t.rename_block.get(name).copied().unwrap_or(name);
    let mut c = Compound::new();
    c.insert("Name", Tag::String(name.into()));
    if !props.is_empty() {
        let mut p = Compound::new();
        for (k, v) in props {
            p.insert(k, Tag::String(v.into()));
        }
        c.insert("Properties", Tag::Compound(p));
    }
    Some(Tag::Compound(c))
}

/// A legacy block entity in 1.13.2's form; `block` is the flattened state
/// at its position (a trapped chest's block entity is the chest's before 1624).
pub fn block_entity(c: &mut Compound, block: Option<&str>, report: &mut Report) {
    let t = tables();
    if let Some(new) = c.get_str("id").and_then(|id| t.block_entities.get(id)) {
        c.insert("id", Tag::String((*new).into()));
    }
    walk_items(c, report);
    let id = c.get_str("id").unwrap_or_default().to_owned();
    match id.as_str() {
        // 1451: banner colours counted from the other end.
        "minecraft:banner" => {
            if let Some(b) = c.get_i64("Base") {
                c.insert("Base", Tag::Int(i32::try_from(15 - b).unwrap_or(0)));
            }
            if let Some(Tag::List(patterns)) = c.get("Patterns").cloned() {
                let items: Vec<Tag> = patterns
                    .iter()
                    .map(|p| match p {
                        Tag::Compound(p) => {
                            let mut p = p.clone();
                            if let Some(n) = p.get_i64("Color") {
                                p.insert("Color", Tag::Int(i32::try_from(15 - n).unwrap_or(0)));
                            }
                            Tag::Compound(p)
                        }
                        other => other.clone(),
                    })
                    .collect();
                c.insert("Patterns", Tag::List(List::from_items(items).unwrap_or(patterns)));
            }
        }
        // 1451: a moving piston's block by number.
        "minecraft:piston" => {
            if let (Some(block), data) = (c.get_i64("blockId"), c.get_i64("blockData").unwrap_or(0)) {
                if let Some(state) = block_state_compound((block << 4) | (data & 15)) {
                    c.insert("blockState", state);
                }
                c.remove("blockId");
                c.remove("blockData");
            }
        }
        "minecraft:jukebox" => {
            if let Some(record) = c.get_i64("Record").filter(|&n| n > 0).and_then(|n| t.items.get(&n)) {
                let mut item = Compound::new();
                item.insert("id", Tag::String((*record).into()));
                item.insert("Count", Tag::Byte(1));
                let mut tag = Tag::Compound(item);
                walk_items_tag(&mut tag, report);
                c.insert("RecordItem", tag);
            }
        }
        "minecraft:mob_spawner" => spawner_entities(c, report),
        _ => {}
    }
    // 1458: names as text.
    if t.nameable.contains(id.as_str()) || id == "minecraft:command_block" {
        name_to_component(c);
    }
    // 1624: a trapped chest's own block entity. (The 1510 renames are of
    // blocks, items and entities: a spawner's block entity stays
    // `minecraft:mob_spawner` until 1.14.)
    if id == "minecraft:chest" && block.is_some_and(|b| name_of(b) == "minecraft:trapped_chest") {
        c.insert("id", Tag::String("minecraft:trapped_chest".into()));
    }
}

fn name_to_component(c: &mut Compound) {
    if let Some(name) = c.get_str("CustomName").map(str::to_owned) {
        if name.is_empty() {
            c.remove("CustomName");
        } else {
            c.insert("CustomName", text_component(&name));
        }
    }
}

/// An entity id by its old name (1.11) and its 1.13 name (1510).
fn entity_id(e: &mut Compound) {
    let t = tables();
    if let Some(mut id) = e.get_str("id").map(str::to_owned) {
        if let Some(new) = t.entities.get(id.as_str()) {
            (*new).clone_into(&mut id);
        }
        if let Some(new) = t.rename_entity.get(id.as_str()) {
            (*new).clone_into(&mut id);
        }
        e.insert("id", Tag::String(id.as_str().into()));
    }
}

/// The entities a spawner makes, upgraded as entities: the game's DataFixer
/// takes `SpawnData` and each of `SpawnPotentials` for one (a falling
/// block's `Tile` becomes its `BlockState` there too).
fn spawner_entities(c: &mut Compound, report: &mut Report) {
    if let Some(Tag::Compound(mut e)) = c.get("SpawnData").cloned() {
        entity(&mut e, report);
        c.insert("SpawnData", Tag::Compound(e));
    }
    if let Some(Tag::List(list)) = c.get("SpawnPotentials").cloned() {
        let items: Vec<Tag> = list
            .iter()
            .map(|p| match p {
                Tag::Compound(p) => {
                    let mut p = p.clone();
                    if let Some(Tag::Compound(mut e)) = p.get("Entity").cloned() {
                        entity(&mut e, report);
                        p.insert("Entity", Tag::Compound(e));
                    }
                    Tag::Compound(p)
                }
                other => other.clone(),
            })
            .collect();
        c.insert("SpawnPotentials", Tag::List(List::from_items(items).unwrap_or(list)));
    }
}

/// A legacy entity in 1.13.2's form, its riders with it.
pub fn entity(e: &mut Compound, report: &mut Report) {
    let t = tables();
    entity_id(e);
    walk_items(e, report);
    let id = e.get_str("id").unwrap_or_default().to_owned();
    // 1451: a block an entity holds, by number.
    let block_of = |e: &Compound, name_key: &str, data_key: &str| -> Option<Tag> {
        let block = match e.get(name_key)? {
            Tag::String(s) => *t.falling.get(s.to_string_lossy().as_ref())?,
            other => other.as_i64()?,
        };
        block_state_compound((block << 4) | (e.get_i64(data_key).unwrap_or(0) & 15))
    };
    match id.as_str() {
        "minecraft:falling_block" => {
            let state = block_of(e, "Block", "Data")
                .or_else(|| block_of(e, "TileID", "Data"))
                .or_else(|| block_of(e, "Tile", "Data"));
            if let Some(s) = state {
                e.insert("BlockState", s);
            }
            for k in ["Block", "Data", "TileID", "Tile"] {
                e.remove(k);
            }
        }
        "minecraft:enderman" => {
            if let Some(s) = block_of(e, "carried", "carriedData") {
                e.insert("carriedBlockState", s);
            }
            e.remove("carried");
            e.remove("carriedData");
        }
        // 1451: collars counted from the other end.
        "minecraft:wolf" => {
            if let Some(n) = e.get_i64("CollarColor") {
                e.insert("CollarColor", Tag::Byte(i8::try_from(15 - n).unwrap_or(0)));
            }
        }
        // 1456: facing among six directions.
        "minecraft:item_frame" => {
            if let Some(n) = e.get_i64("Facing") {
                let d = match n {
                    0 => 3,
                    1 => 4,
                    3 => 5,
                    _ => 2,
                };
                e.insert("Facing", Tag::Byte(d));
            }
        }
        // 1460: painting names namespaced.
        "minecraft:painting" => {
            if let Some(m) = e.get_str("Motive").map(str::to_lowercase) {
                let m = t.paintings.get(m.as_str()).map_or(m.clone(), |s| (*s).to_owned());
                e.insert("Motive", Tag::String(format!("minecraft:{m}").as_str().into()));
            }
        }
        // 1474: purple was the shulker's own colour, now none.
        "minecraft:shulker" => {
            if e.get_i64("Color") == Some(10) {
                e.insert("Color", Tag::Byte(16));
            }
        }
        // 1451: the block an arrow sticks in; other things thrown forget it.
        "minecraft:arrow" | "minecraft:spectral_arrow" => {
            if let Some(s) = block_of(e, "inTile", "inData") {
                e.insert("inBlockState", s);
            }
            e.remove("inTile");
            e.remove("inData");
        }
        "minecraft:egg"
        | "minecraft:ender_pearl"
        | "minecraft:fireball"
        | "minecraft:potion"
        | "minecraft:small_fireball"
        | "minecraft:snowball"
        | "minecraft:wither_skull"
        | "minecraft:xp_bottle" => _ = e.remove("inTile"),
        _ => {
            if id.ends_with("minecart") {
                if let Some(s) = block_of(e, "DisplayTile", "DisplayData") {
                    e.insert("DisplayState", s);
                }
                e.remove("DisplayTile");
                e.remove("DisplayData");
                if id == "minecraft:spawner_minecart" {
                    spawner_entities(e, report);
                }
            }
        }
    }
    if let Some(Tag::Compound(mut held)) = e.get("TileEntityData").cloned() {
        block_entity(&mut held, None, report);
        e.insert("TileEntityData", Tag::Compound(held));
    }
    // 1458: names as text.
    name_to_component(e);
    if let Some(Tag::List(riders)) = e.get("Passengers").cloned() {
        let items: Vec<Tag> = riders
            .iter()
            .map(|r| match r {
                Tag::Compound(r) => {
                    let mut r = r.clone();
                    entity(&mut r, report);
                    Tag::Compound(r)
                }
                other => other.clone(),
            })
            .collect();
        e.insert("Passengers", Tag::List(List::from_items(items).unwrap_or(riders)));
    }
}

/// A player a Minecraft before 1.13 saved, in 1.13.2's form: what they carry
/// by its names since.
pub fn player(data: &mut Compound, version: i32, report: &mut Report) {
    old::player(data, version);
    walk_items(data, report);
}

fn is_legacy_item(c: &Compound) -> bool {
    c.contains_key("id") && c.contains_key("Count")
}

fn walk_items_tag(tag: &mut Tag, report: &mut Report) {
    match tag {
        Tag::Compound(c) => {
            if is_legacy_item(c) {
                item(c, report);
            } else {
                walk_items(c, report);
            }
        }
        Tag::List(l) if l.kind() == TagKind::Compound || l.kind() == TagKind::List => {
            let items = l
                .iter()
                .map(|t| {
                    let mut t = t.clone();
                    walk_items_tag(&mut t, report);
                    t
                })
                .collect();
            *l = List::from_items(items).unwrap_or_else(|_| l.clone());
        }
        _ => {}
    }
}

/// Every item stack inside a compound (not the compound itself).
fn walk_items(c: &mut Compound, report: &mut Report) {
    let mut out = Compound::new();
    for (k, v) in c.iter() {
        let mut v = v.clone();
        // Riders are entities, done on their own.
        if k.to_string_lossy() != "Passengers" {
            walk_items_tag(&mut v, report);
        }
        out.insert(k.clone(), v);
    }
    *c = out;
}

/// A block's old name as its first state's new one; a name 1.12 did not have stays.
fn block_name(name: &Tag) -> Tag {
    let t = tables();
    let Tag::String(s) = name else { return name.clone() };
    let old = s.to_string_lossy();
    let full = if old.contains(':') { old.into_owned() } else { format!("minecraft:{old}") };
    let new = t
        .falling
        .get(full.as_str())
        .and_then(|n| t.blocks.get(usize::try_from(n << 4).ok()?))
        .map(|s| name_of(s))
        .filter(|n| *n != FILTER_ME);
    let new = new.map(|n| t.rename_block.get(n).copied().unwrap_or(n));
    new.map_or_else(|| name.clone(), |n| Tag::String(n.into()))
}

/// Names the kind of block entity an item keeps, by the item: versions
/// before 1.13 left it out, and the game adds it before its fixes run.
pub(crate) fn name_block_entity(be: &mut Compound, item: &str) {
    if be.contains_key("id") {
        return;
    }
    let path = item.trim_start_matches("minecraft:");
    let kind = match path {
        "chest" | "trapped_chest" => "chest",
        "lit_furnace" => "furnace",
        "standing_banner" | "wall_banner" => "banner",
        "standing_sign" | "wall_sign" => "sign",
        "repeating_command_block" | "chain_command_block" => "command_block",
        "noteblock" | "banner" | "sign" | "furnace" | "ender_chest" | "jukebox" | "dispenser" | "dropper"
        | "mob_spawner" | "brewing_stand" | "enchanting_table" | "beacon" | "skull" | "daylight_detector"
        | "hopper" | "flower_pot" | "command_block" | "structure_block" | "bed" => path,
        p if p.ends_with("shulker_box") => "shulker_box",
        _ => return,
    };
    be.insert("id", Tag::String(format!("minecraft:{kind}").as_str().into()));
}

/// A legacy item stack in 1.13.2's form.
pub fn item(it: &mut Compound, report: &mut Report) {
    let t = tables();
    // Numeric ids, before 1.8.
    let mut id = match it.get("id") {
        Some(Tag::String(s)) => s.to_string_lossy().into_owned(),
        Some(other) => match other.as_i64().and_then(|n| t.items.get(&n)) {
            Some(name) => (*name).to_owned(),
            None => {
                report.lose(format!("item id {}", other.as_i64().unwrap_or(0)));
                "minecraft:air".to_owned()
            }
        },
        None => return,
    };
    let damage = it.get_i64("Damage").unwrap_or(0);
    let mut tag = it.get_compound("tag").cloned();
    // Items inside it first: a shulker box's contents, an entity in a spawn egg.
    if let Some(tg) = tag.as_mut() {
        if let Some(Tag::Compound(mut be)) = tg.get("BlockEntityTag").cloned() {
            name_block_entity(&mut be, &id);
            block_entity(&mut be, None, report);
            tg.insert("BlockEntityTag", Tag::Compound(be));
        }
        if let Some(Tag::Compound(mut e)) = tg.get("EntityTag").cloned() {
            entity(&mut e, report);
            tg.insert("EntityTag", Tag::Compound(e));
        }
    }
    // 1451: map ids, then flattening by damage, damage into the tag, spawn eggs.
    if id == "minecraft:filled_map" {
        tag.get_or_insert_with(Compound::new).insert("map", Tag::Int(i32::try_from(damage).unwrap_or(0)));
    }
    let original = id.clone();
    if t.ids.contains(original.as_str()) {
        let new = t
            .flatten
            .get(format!("{original}.{damage}").as_str())
            .or_else(|| t.flatten.get(format!("{original}.0").as_str()));
        if let Some(new) = new {
            (*new).clone_into(&mut id);
        }
    }
    if t.damage.contains(original.as_str()) {
        tag.get_or_insert_with(Compound::new).insert("Damage", Tag::Int(i32::try_from(damage).unwrap_or(0)));
    }
    it.remove("Damage");
    if id == "minecraft:spawn_egg" {
        let entity = tag.as_ref().and_then(|tg| tg.get_compound("EntityTag")).and_then(|e| e.get_str("id"));
        // These have eggs of their own only since 1.19.3; an egg spawns what its tag says either way.
        const EGGLESS: [&str; 4] =
            ["minecraft:ender_dragon", "minecraft:wither", "minecraft:snow_golem", "minecraft:iron_golem"];
        id = entity
            .filter(|e| !EGGLESS.contains(e))
            .and_then(|e| t.spawn_eggs.get(e))
            .map_or("minecraft:pig_spawn_egg", |s| s)
            .to_owned();
    }
    if let Some(tg) = tag.as_mut() {
        // 1451: the blocks an item works on in adventure mode, by their new names.
        for key in ["CanDestroy", "CanPlaceOn"] {
            if let Some(Tag::List(blocks)) = tg.get(key).cloned() {
                let items = blocks.iter().map(block_name).collect();
                tg.insert(key, Tag::List(List::from_items(items).unwrap_or(blocks)));
            }
        }
        // 1458: the name as text.
        if let Some(Tag::Compound(mut display)) = tg.get("display").cloned()
            && let Some(name) = display.get_str("Name").map(str::to_owned)
        {
            display.insert("Name", text_component(&name));
            tg.insert("display", Tag::Compound(display));
        }
    }
    // 1474, 1490.
    for (from, to) in ITEM_RENAMES_1474 {
        if id == from {
            to.clone_into(&mut id);
        }
    }
    if let Some((_, to)) = ITEM_RENAMES_1490.iter().find(|(from, _)| *from == id) {
        (*to).clone_into(&mut id);
    }
    // 1494: enchantments by name.
    if let Some(tg) = tag.as_mut() {
        let named = |list: &List| -> Tag {
            let items: Vec<Tag> = list
                .iter()
                .map(|e| match e {
                    Tag::Compound(e) => {
                        let mut e = e.clone();
                        let n = e.get_i64("id").unwrap_or(0);
                        e.insert("id", Tag::String(t.enchantments.get(&n).map_or("null", |s| s).into()));
                        Tag::Compound(e)
                    }
                    other => other.clone(),
                })
                .collect();
            Tag::List(List::from_items(items).unwrap_or_else(|_| list.clone()))
        };
        if let Some(Tag::List(ench)) = tg.remove("ench") {
            tg.insert("Enchantments", named(&ench));
        }
        if let Some(Tag::List(stored)) = tg.get("StoredEnchantments").cloned() {
            tg.insert("StoredEnchantments", named(&stored));
        }
    }
    // 1510.
    if let Some(new) = t.rename_item.get(id.as_str()) {
        (*new).clone_into(&mut id);
    }
    it.insert("id", Tag::String(id.as_str().into()));
    if let Some(tg) = tag {
        it.insert("tag", Tag::Compound(tg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(s: &str) -> Compound {
        match cubit_nbt::snbt::parse(s) {
            Ok(Tag::Compound(c)) => c,
            other => panic!("{other:?}"),
        }
    }

    fn show(c: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(&Tag::Compound(c.clone()))
    }

    #[test]
    fn the_game_s_tables_are_whole() {
        let t = tables();
        assert_eq!(t.blocks[16], "minecraft:stone");
        assert_eq!(t.blocks[17], "minecraft:granite");
        assert_eq!(t.blocks[35 * 16 + 14], "minecraft:red_wool");
        assert!(t.fix.contains(&144) && t.items.get(&276) == Some(&"minecraft:diamond_sword"));
    }

    /// A column of `ids` bottom to top, with block entities at heights.
    fn column(ids: &[(u16, u16)], entities: Vec<(i32, &str)>) -> (Vec<String>, Vec<([i32; 3], Compound)>) {
        let ids: Vec<u16> = ids.iter().map(|(id, meta)| id << 4 | meta).collect();
        let mut be: Vec<([i32; 3], Compound)> =
            entities.into_iter().map(|(y, s)| ([0, y, 0], snbt(s))).collect();
        let size = [1, u32::try_from(ids.len()).unwrap(), 1];
        let flat = flatten_blocks(
            LegacyBox { size, ids: &ids, block_entities: &mut be, converted: false },
            &mut Report::default(),
        );
        (flat.states(), be)
    }

    #[test]
    fn blocks_take_what_their_block_entities_and_neighbours_say() {
        // Grass under snow; a blue bed; a red-flowered pot; a door's two halves.
        let (s, _) = column(&[(2, 0), (78, 0)], vec![]);
        assert_eq!(s[0], "minecraft:grass_block[snowy=true]");
        let (s, be) = column(&[(26, 8)], vec![(0, r#"{id: "minecraft:bed", color: 11}"#)]);
        assert!(s[0].starts_with("minecraft:blue_bed["), "{s:?}");
        assert_eq!(be.len(), 1, "a bed keeps its block entity");
        let (s, be) = column(
            &[(140, 0)],
            vec![(0, r#"{id: "minecraft:flower_pot", Item: "minecraft:red_flower", Data: 2}"#)],
        );
        assert_eq!((s[0].as_str(), be.len()), ("minecraft:potted_allium", 0));
        let (s, _) = column(&[(64, 1), (64, 9)], vec![]);
        assert_eq!(s[0], "minecraft:oak_door[facing=south,half=lower,hinge=right,open=false,powered=false]");
        assert_eq!(s[1], "minecraft:oak_door[facing=south,half=upper,hinge=right,open=false,powered=false]");
        // A skull without its block entity is air; with it, a wither skeleton's.
        assert_eq!(column(&[(144, 1)], vec![]).0[0], "minecraft:air");
        let (s, be) = column(&[(144, 1)], vec![(0, r#"{id: "minecraft:skull", SkullType: 1b, Rot: 5b}"#)]);
        assert_eq!(s[0], "minecraft:wither_skeleton_skull[rotation=5]");
        assert_eq!(
            show(&be[0].1),
            r#"{id: "minecraft:skull", SkullType: 1b, Rot: 5b}"#,
            "kept as the game keeps it"
        );
        // A sunflower's top; leaves by a log.
        assert_eq!(column(&[(175, 0), (175, 8)], vec![]).0[1], "minecraft:sunflower[half=upper]");
        let (s, _) = column(&[(17, 0), (18, 0), (18, 0), (18, 4)], vec![]);
        assert_eq!(
            &s[1..],
            [
                "minecraft:oak_leaves[distance=1,persistent=false]",
                "minecraft:oak_leaves[distance=2,persistent=false]",
                "minecraft:oak_leaves[distance=3,persistent=true]"
            ]
        );
    }

    fn compound(pairs: Vec<(&str, Tag)>) -> Compound {
        let mut c = Compound::new();
        for (k, v) in pairs {
            c.insert(k, v);
        }
        c
    }

    /// A chunk 1.12 saved at x 2, z -1: grass under snow, a chest with its block entity, a pig, a mod's block.
    fn chunk_1_12() -> NamedTag {
        let mut blocks = vec![0i8; 4096];
        let mut data = vec![0i8; 2048];
        let mut add = vec![0i8; 2048];
        let at = |x: usize, y: usize, z: usize| (y * 16 + z) * 16 + x;
        blocks[at(1, 0, 2)] = 2;
        blocks[at(1, 1, 2)] = 78;
        blocks[at(3, 0, 0)] = 54;
        data[at(3, 0, 0) >> 1] = 2; // Facing north, in the low nibble of an even index.
        blocks[at(7, 0, 7)] = 1;
        add[at(7, 0, 7) >> 1] = 0x10; // Odd index: block id 256 + 1, a mod's.
        let section = compound(vec![
            ("Y", Tag::Byte(4)),
            ("Blocks", Tag::ByteArray(blocks)),
            ("Data", Tag::ByteArray(data)),
            ("Add", Tag::ByteArray(add)),
            ("BlockLight", Tag::ByteArray(vec![0; 2048])),
            ("SkyLight", Tag::ByteArray(vec![-1; 2048])),
        ]);
        let mut biomes = vec![1i8; 256];
        biomes[0] = -56; // 200, stored as an unsigned byte.
        let level = compound(vec![
            ("xPos", Tag::Int(2)),
            ("zPos", Tag::Int(-1)),
            ("InhabitedTime", Tag::Long(90)),
            ("Sections", Tag::List(List::from_items(vec![Tag::Compound(section)]).unwrap())),
            ("Biomes", Tag::ByteArray(biomes)),
            (
                "TileEntities",
                Tag::List(
                    List::from_items(vec![Tag::Compound(snbt(
                        r#"{id: "minecraft:chest", x: 35, y: 64, z: -16, Items: []}"#,
                    ))])
                    .unwrap(),
                ),
            ),
            (
                "Entities",
                Tag::List(
                    List::from_items(vec![Tag::Compound(snbt(
                        r#"{id: "Pig", Pos: [36.5d, 65.0d, -15.5d]}"#,
                    ))])
                    .unwrap(),
                ),
            ),
        ]);
        NamedTag::new(Tag::Compound(compound(vec![
            ("DataVersion", Tag::Int(1343)),
            ("Level", Tag::Compound(level)),
        ])))
    }

    #[test]
    fn a_chunk_1_12_saved_reads_as_1_13_2_upgrades_it() {
        let mut report = Report::default();
        let chunk = flatten_chunk(&chunk_1_12(), &mut report).unwrap();
        assert_eq!(
            (chunk.data_version(), chunk.position(), chunk.inhabited_ticks()),
            (FLATTENED, (2, -1), Some(90))
        );
        let name = |x, y, z| chunk.block(x, y, z).map(ToString::to_string).unwrap_or_default();
        assert_eq!(name(1, 64, 2), "minecraft:grass_block[snowy=true]");
        assert_eq!(name(1, 65, 2), "minecraft:snow[layers=1]");
        assert!(name(3, 64, 0).starts_with("minecraft:chest[facing=north"), "{}", name(3, 64, 0));
        assert_eq!(name(7, 64, 7), "minecraft:air", "a mod's block has no 1.13 form");
        assert_eq!(report.lost.get("block id 257 (a mod's)"), Some(&1));
        assert_eq!(name(0, 70, 0), "minecraft:air");
        let chest: Vec<_> =
            chunk.block_entities().map(|b| (b.id().map(str::to_owned), b.position())).collect();
        assert_eq!(
            chest,
            [(Some("minecraft:chest".to_owned()), Some([35, 64, -16]))],
            "kept where it is in the world"
        );
        let pigs: Vec<_> = chunk.entities().map(|e| e.id().map(str::to_owned)).collect();
        assert_eq!(pigs, [Some("minecraft:pig".to_owned())]);
        assert_eq!(chunk.legacy_biomes().map(|b| (b[0], b[1])), Some((200, 1)));
        // Sections not stored stay out, and the light of the one stored is kept.
        assert_eq!(chunk.sections().iter().map(|s| s.y).collect::<Vec<_>>(), [4]);
        let light = chunk
            .nbt()
            .tag
            .as_compound()
            .and_then(|c| c.get_compound("Level"))
            .and_then(|l| l.get_list("Sections"))
            .map(|l| l.items()[0].clone());
        assert!(
            matches!(light, Some(Tag::Compound(c)) if matches!(c.get("SkyLight"), Some(Tag::ByteArray(b)) if b[0] == -1))
        );
    }

    #[test]
    fn chunks_of_1_13_on_read_as_stored_and_older_ones_by_their_version() {
        // 1.11 named its entities anew; 1.8 wrote no version, and its pig by the old name.
        for version in [Some(512), None] {
            let mut doc = chunk_1_12();
            if let Tag::Compound(c) = &mut doc.tag {
                match version {
                    Some(v) => _ = c.insert("DataVersion", Tag::Int(v)),
                    None => _ = c.remove("DataVersion"),
                }
            }
            let chunk = readable_chunk(doc).unwrap();
            assert_eq!(
                chunk.entities().next().and_then(|e| e.id().map(str::to_owned)).as_deref(),
                Some("minecraft:pig")
            );
            assert!(chunk.is_read_only());
        }
        let flat = flatten_chunk(&chunk_1_12(), &mut Report::default()).unwrap();
        let again = readable_chunk(flat.nbt().clone()).unwrap();
        assert_eq!(again.data_version(), FLATTENED, "a chunk of 1.13.2 is read as it is");
    }

    /// The columns of a chunk of before 1.2: x, then z, then y.
    #[test]
    fn a_chunk_of_before_1_2_reads_by_its_columns() {
        let (mut blocks, mut data) = (vec![0i8; 32768], vec![0i8; 16384]);
        let mut put = |x: usize, y: usize, z: usize, id: i8, meta: i8| {
            let at = (x * 16 + z) * 128 + y;
            blocks[at] = id;
            data[at >> 1] |= if at & 1 == 0 { meta } else { meta << 4 };
        };
        put(3, 70, 5, 35, 14); // Red wool.
        put(15, 127, 0, 17, 2); // A birch log at the very top.
        put(1, 10, 2, 64, 3); // A door's halves: the upper one repeats the lower.
        put(1, 11, 2, 64, 3 | 4); // With the bit for "hinge right" of later versions left unset below.
        let level = compound(vec![
            ("xPos", Tag::Int(-4)),
            ("zPos", Tag::Int(7)),
            ("Blocks", Tag::ByteArray(blocks)),
            ("Data", Tag::ByteArray(data)),
            ("BlockLight", Tag::ByteArray(vec![0; 16384])),
            ("SkyLight", Tag::ByteArray(vec![0; 16384])),
            ("HeightMap", Tag::ByteArray(vec![0; 256])),
            ("Entities", Tag::List(List::empty(TagKind::Compound))),
            ("TileEntities", Tag::List(List::empty(TagKind::Compound))),
        ]);
        let doc = NamedTag::new(Tag::Compound(compound(vec![("Level", Tag::Compound(level))])));
        let chunk = readable_chunk(doc).unwrap();
        let block = |x, y, z| chunk.block(x, y, z).map(ToString::to_string).unwrap_or_default();
        assert_eq!(chunk.position(), (-4, 7));
        assert_eq!(block(3, 70, 5), "minecraft:red_wool");
        assert_eq!(block(15, 127, 0), "minecraft:birch_log[axis=y]");
        assert!(block(1, 10, 2).contains("half=lower,hinge=left"), "{}", block(1, 10, 2));
        assert!(chunk.is_read_only() && chunk.sections().iter().filter(|s| s.blocks.is_some()).count() == 3);
    }

    #[test]
    fn items_take_their_flattened_names() {
        let mut report = Report::default();
        let mut wool = snbt(r#"{id: "minecraft:wool", Damage: 14s, Count: 3b}"#);
        item(&mut wool, &mut report);
        assert_eq!(show(&wool), r#"{id: "minecraft:red_wool", Count: 3b}"#);
        let mut sword = snbt(
            r#"{id: 276s, Damage: 5s, Count: 1b, tag: {ench: [{id: 16s, lvl: 2s}], display: {Name: "Blade"}}}"#,
        );
        item(&mut sword, &mut report);
        let s = show(&sword);
        assert!(
            s.contains(r#"id: "minecraft:diamond_sword""#)
                && s.contains("Damage: 5")
                && s.contains(r#"Enchantments: [{id: "minecraft:sharpness", lvl: 2s}]"#),
            "{s}"
        );
        assert!(s.contains(r#"Name: "{\"text\":\"Blade\"}""#), "{s}");
        let mut egg = snbt(
            r#"{id: "minecraft:spawn_egg", Count: 1b, Damage: 0s, tag: {EntityTag: {id: "minecraft:zombie"}}}"#,
        );
        item(&mut egg, &mut report);
        assert_eq!(egg.get_str("id"), Some("minecraft:zombie_spawn_egg"));
        assert!(report.lost.is_empty());
    }

    #[test]
    fn entities_take_their_new_names_and_forms() {
        let mut r = Report::default();
        let mut e = snbt(
            r#"{id: "PigZombie", CustomName: "Bob", HandItems: [{id: "minecraft:golden_sword", Damage: 3s, Count: 1b}, {}]}"#,
        );
        entity(&mut e, &mut r);
        let s = show(&e);
        assert!(
            s.contains(r#"id: "minecraft:zombie_pigman""#)
                && s.contains(r#"CustomName: "{\"text\":\"Bob\"}""#)
                && s.contains(r#"tag: {Damage: 3}"#),
            "{s}"
        );
        let mut frame = snbt(r#"{id: "minecraft:item_frame", Facing: 1b}"#);
        entity(&mut frame, &mut r);
        assert_eq!(frame.get_i64("Facing"), Some(4));
        let mut sand = snbt(r#"{id: "minecraft:falling_block", Block: "minecraft:sand", Data: 1b}"#);
        entity(&mut sand, &mut r);
        assert_eq!(
            show(&sand),
            r#"{id: "minecraft:falling_block", BlockState: {Name: "minecraft:red_sand"}}"#
        );
        // A spawner's entity is upgraded as an entity (a Sonic map of 1.8 spawns falling sand).
        let mut spawner = snbt(
            r#"{id: "minecraft:mob_spawner", SpawnData: {id: "FallingSand", Tile: 12b, Data: 0b}, SpawnPotentials: [{Weight: 1, Entity: {id: "FallingSand", Tile: 12b, Data: 1b}}]}"#,
        );
        block_entity(&mut spawner, None, &mut r);
        let s = show(&spawner);
        assert!(
            s.contains(r#"SpawnData: {id: "minecraft:falling_block", BlockState: {Name: "minecraft:sand"}}"#),
            "{s}"
        );
        assert!(
            s.contains(
                r#"Entity: {id: "minecraft:falling_block", BlockState: {Name: "minecraft:red_sand"}}"#
            ),
            "{s}"
        );
    }
}
