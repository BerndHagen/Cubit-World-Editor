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

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::Report;

/// The data version the flattened data is in: 1.13.2's.
pub const FLATTENED: i32 = 1631;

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
const ITEM_RENAMES_1474: [(&str, &str); 1] = [("minecraft:purple_shulker_box", "minecraft:shulker_box")];
const ITEM_RENAMES_1490: [(&str, &str); 3] = [
    ("minecraft:melon_block", "minecraft:melon"),
    ("minecraft:melon", "minecraft:melon_slice"),
    ("minecraft:speckled_melon", "minecraft:glistering_melon_slice"),
];

#[derive(Default)]
struct Tables {
    blocks: Vec<&'static str>,
    fix: HashSet<u16>,
    single: HashMap<&'static str, &'static str>,
    maps: HashMap<(&'static str, &'static str), &'static str>,
    items: HashMap<i64, &'static str>,
    flatten: HashMap<&'static str, &'static str>,
    ids: HashSet<&'static str>,
    damage: HashSet<&'static str>,
    entities: HashMap<&'static str, &'static str>,
    block_entities: HashMap<&'static str, &'static str>,
    spawn_eggs: HashMap<&'static str, &'static str>,
    enchantments: HashMap<i64, &'static str>,
    paintings: HashMap<&'static str, &'static str>,
    falling: HashMap<&'static str, i64>,
    nameable: HashSet<&'static str>,
    rename_entity: HashMap<&'static str, &'static str>,
    rename_block: HashMap<&'static str, &'static str>,
    rename_item: HashMap<&'static str, &'static str>,
}

fn tables() -> &'static Tables {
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
}

/// The 1.13.2 state of each position of the box, as `minecraft:name[...]`.
pub fn flatten_blocks(b: LegacyBox<'_>, report: &mut Report) -> Vec<String> {
    let t = tables();
    let [sx, sy, sz] = b.size.map(|v| v as usize);
    let index = |x: usize, y: usize, z: usize| (y * sz + z) * sx + x;
    let mut states: Vec<String> = b
        .ids
        .iter()
        .map(|&id| match t.blocks.get(usize::from(id)) {
            Some(s) => (*s).to_owned(),
            None => {
                report.lose(format!("block id {} (a mod's)", id >> 4));
                "minecraft:air".to_owned()
            }
        })
        .collect();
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
    // Fixed in the game's order: section by section from the bottom, each by block id.
    let mut order: Vec<usize> = (0..states.len()).filter(|&i| t.fix.contains(&(b.ids[i] >> 4))).collect();
    order.sort_by_key(|&i| (pos(i)[1] / 16, b.ids[i] >> 4, i));
    for i in order {
        let id = b.ids[i] >> 4;
        let entity = at.get(&pos(i)).copied().filter(|e| !removed.contains(e));
        let int = |e: Option<usize>, key: &str, default: i64, entities: &Vec<([i32; 3], Compound)>| {
            e.and_then(|e| entities[e].1.get_i64(key)).unwrap_or(default)
        };
        let up_name = above(i).map_or("minecraft:air", |a| name_of(&states[a])).to_owned();
        match id {
            2 | 3 | 110 => {
                let (block, snowy) = match id {
                    2 => ("minecraft:grass_block", "SNOWY_GRASS"),
                    3 => ("minecraft:podzol", "SNOWY_PODZOL"),
                    _ => ("minecraft:mycelium", "SNOWY_MYCELIUM"),
                };
                if name_of(&states[i]) == block
                    && matches!(up_name.as_str(), "minecraft:snow" | "minecraft:snow_layer")
                {
                    states[i] = single(snowy);
                }
            }
            25 => {
                if let Some(e) = entity {
                    let powered = int(Some(e), "powered", 0, b.block_entities) != 0;
                    let note = int(Some(e), "note", 0, b.block_entities).clamp(0, 24);
                    removed.insert(e);
                    states[i] = map("NOTE_BLOCK_MAP", &format!("{powered}{note}"))
                        .unwrap_or_else(|| map("NOTE_BLOCK_MAP", "false0").unwrap_or_default());
                }
            }
            26 => {
                let colour = int(entity, "color", 0, b.block_entities);
                if entity.is_some() && colour != 14 && (0..16).contains(&colour) {
                    let s = &states[i];
                    let key = format!(
                        "{}{}{}{colour}",
                        property(s, "facing"),
                        property(s, "occupied"),
                        property(s, "part")
                    );
                    if let Some(m) = map("BED_BLOCK_MAP", &key) {
                        states[i] = m;
                    }
                }
            }
            176 | 177 => {
                let colour = int(entity, "Base", 0, b.block_entities);
                if entity.is_some() && colour != 15 && (0..16).contains(&colour) {
                    let side = property(&states[i], if id == 176 { "rotation" } else { "facing" });
                    if let Some(m) = map("BANNER_BLOCK_MAP", &format!("{side}_{colour}")) {
                        states[i] = m;
                    }
                }
            }
            64 | 71 | 193..=197 => {
                let s = states[i].clone();
                let name = name_of(&s);
                if name.ends_with("_door")
                    && property(&s, "half") == "lower"
                    && let Some(a) = above(i).filter(|&a| name_of(&states[a]) == name)
                {
                    {
                        let up = states[a].clone();
                        let (facing, open) = (property(&s, "facing"), property(&s, "open"));
                        let (hinge, powered) = (property(&up, "hinge"), property(&up, "powered"));
                        if let Some(m) =
                            map("DOOR_MAP", &format!("{name}{facing}lower{hinge}{open}{powered}"))
                        {
                            states[i] = m;
                        }
                        if let Some(m) =
                            map("DOOR_MAP", &format!("{name}{facing}upper{hinge}{open}{powered}"))
                        {
                            states[a] = m;
                        }
                    }
                }
            }
            86 => {
                let down = below(i).map_or("minecraft:air", |d| name_of(&states[d]));
                if name_of(&states[i]) == "minecraft:carved_pumpkin"
                    && matches!(down, "minecraft:grass_block" | "minecraft:dirt")
                {
                    states[i] = single("PUMPKIN");
                }
            }
            140 => {
                if let Some(e) = entity {
                    let c = &b.block_entities[e].1;
                    let item = c.get_str("Item").unwrap_or("");
                    let key = format!("{item}{}", c.get_i64("Data").unwrap_or(0));
                    removed.insert(e);
                    states[i] = map("FLOWER_POT_MAP", &key)
                        .unwrap_or_else(|| map("FLOWER_POT_MAP", "minecraft:air0").unwrap_or_default());
                }
            }
            144 => {
                if let Some(e) = entity {
                    let c = &mut b.block_entities[e].1;
                    let kind = c.get_i64("SkullType").unwrap_or(0);
                    let facing = property(&states[i], "facing").to_owned();
                    let key = if facing == "up" || facing == "down" {
                        format!("{kind}{}", c.get_i64("Rot").unwrap_or(0))
                    } else {
                        format!("{kind}{facing}")
                    };
                    for k in ["SkullType", "facing", "Rot"] {
                        c.remove(k);
                    }
                    states[i] = map("SKULL_MAP", &key)
                        .unwrap_or_else(|| map("SKULL_MAP", "0north").unwrap_or_default());
                }
            }
            175 if property(&states[i], "half") == "upper" => {
                let down = below(i).map_or("minecraft:air", |d| name_of(&states[d]));
                let upper = match down {
                    "minecraft:sunflower" => Some("UPPER_SUNFLOWER"),
                    "minecraft:lilac" => Some("UPPER_LILAC"),
                    "minecraft:tall_grass" => Some("UPPER_TALL_GRASS"),
                    "minecraft:large_fern" => Some("UPPER_LARGE_FERN"),
                    "minecraft:rose_bush" => Some("UPPER_ROSE_BUSH"),
                    "minecraft:peony" => Some("UPPER_PEONY"),
                    _ => None,
                };
                if let Some(u) = upper {
                    states[i] = single(u);
                }
            }
            _ => {}
        }
    }
    // A skull its block entity did not decide is air, as the game writes it.
    for s in &mut states {
        if name_of(s) == FILTER_ME {
            "minecraft:air".clone_into(s);
        }
    }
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
    for s in &mut states {
        let (name, props) = parts(s);
        if let Some((_, to)) = BLOCK_RENAMES.iter().find(|(from, _)| *from == name) {
            *s = join(to, &props);
        }
    }
    leaves(&mut states, b.size);
    for s in &mut states {
        let (name, props) = parts(s);
        if let Some(to) = t.rename_block.get(name) {
            *s = join(to, &props);
        }
    }
    states
}

fn is_log(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    let wood = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];
    wood.iter().any(|w| {
        path == format!("{w}_log") || path == format!("stripped_{w}_log") || path == format!("{w}_bark")
    })
}

fn is_leaves(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"].iter().any(|w| path == format!("{w}_leaves"))
}

/// Leaves as 1.13 keeps them (`LeavesFix`): `persistent` where they did not
/// decay, and `distance` from the nearest log through leaves, 7 at most.
fn leaves(states: &mut [String], size: [u32; 3]) {
    let [sx, sy, sz] = size.map(|v| v as usize);
    let mut distance: Vec<u8> = vec![u8::MAX; states.len()];
    let mut front: Vec<usize> = Vec::new();
    for (i, s) in states.iter().enumerate() {
        let name = name_of(s);
        if is_log(name) {
            front.push(i);
            distance[i] = 0;
        } else if is_leaves(name) {
            distance[i] = 7;
        }
    }
    for d in 1..7u8 {
        let mut next = Vec::new();
        for &i in &front {
            let (y, rest) = (i / (sx * sz), i % (sx * sz));
            let (z, x) = (rest / sx, rest % sx);
            let mut near = Vec::with_capacity(6);
            if x > 0 {
                near.push(i - 1);
            }
            if x + 1 < sx {
                near.push(i + 1);
            }
            if z > 0 {
                near.push(i - sx);
            }
            if z + 1 < sz {
                near.push(i + sx);
            }
            if y > 0 {
                near.push(i - sx * sz);
            }
            if y + 1 < sy {
                near.push(i + sx * sz);
            }
            for n in near {
                if distance[n] != u8::MAX && distance[n] > d && is_leaves(name_of(&states[n])) {
                    distance[n] = d;
                    next.push(n);
                }
            }
        }
        front = next;
    }
    for (i, s) in states.iter_mut().enumerate() {
        let name = name_of(s).to_owned();
        if is_leaves(&name) {
            let persistent = property(s, "decayable") == "false";
            *s = join(
                &name,
                &[
                    ("distance", &distance[i].to_string()),
                    ("persistent", if persistent { "true" } else { "false" }),
                ],
            );
        }
    }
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
            if let Some(n) = c.get_i64("Record").filter(|&n| n > 0) {
                if let Some(record) = t.items.get(&n) {
                    let mut item = Compound::new();
                    item.insert("id", Tag::String((*record).into()));
                    item.insert("Count", Tag::Byte(1));
                    let mut tag = Tag::Compound(item);
                    walk_items_tag(&mut tag, report);
                    c.insert("RecordItem", tag);
                }
                c.remove("Record");
            }
        }
        "minecraft:mob_spawner" => {
            if let Some(Tag::Compound(mut e)) = c.get("SpawnData").cloned() {
                entity_id(&mut e);
                c.insert("SpawnData", Tag::Compound(e));
            }
            if let Some(Tag::List(list)) = c.get("SpawnPotentials").cloned() {
                let items: Vec<Tag> = list
                    .iter()
                    .map(|p| match p {
                        Tag::Compound(p) => {
                            let mut p = p.clone();
                            if let Some(Tag::Compound(mut e)) = p.get("Entity").cloned() {
                                entity_id(&mut e);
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
        _ => {}
    }
    // 1458: names as text.
    if t.nameable.contains(id.as_str()) {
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
        _ => {
            if id.ends_with("minecart") {
                if let Some(s) = block_of(e, "DisplayTile", "DisplayData") {
                    e.insert("DisplayState", s);
                }
                e.remove("DisplayTile");
                e.remove("DisplayData");
            }
        }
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
            walk_items(&mut be, report);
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
        id = entity.and_then(|e| t.spawn_eggs.get(e)).map_or("minecraft:pig_spawn_egg", |s| s).to_owned();
    }
    if let Some(tg) = tag.as_mut() {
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
        let states =
            flatten_blocks(LegacyBox { size, ids: &ids, block_entities: &mut be }, &mut Report::default());
        (states, be)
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
        assert_eq!(show(&be[0].1), r#"{id: "minecraft:skull"}"#);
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
    }
}
