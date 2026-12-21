//! Data from before 1.12 brought into 1.12.2's form, from which
//! [`crate::legacy`] takes it to 1.13.2: the game's fixes up to data version
//! 1125, in their order. Minecraft 1.8 and older wrote no data version; their
//! data is version 0 here, as it is to the game.
//!
//! Each step is named by the data version it belongs to and leaves data of
//! that version and later alone. `tools/gate/old-chunks.mjs` compares every
//! one with the 1.13.2 server's own upgrade, on data made for it and on
//! real worlds.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_json::Json;
use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::legacy;

/// The last of the fixes here: the red bed's own colour (1.12).
pub const LAST: i32 = 1125;

/// The potions by damage value of 1.8 and older, and the spawn eggs' entities
/// (`data/old-items.txt`, as the 1.13.2 server upgrades each).
const ITEMS: &str = include_str!("../data/old-items.txt");

struct Tables {
    potions: HashMap<i64, &'static str>,
    eggs: HashMap<i64, &'static str>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tables { potions: HashMap::new(), eggs: HashMap::new() };
        for line in ITEMS.lines().filter(|l| !l.starts_with('#')) {
            match line.split('\t').collect::<Vec<_>>().as_slice() {
                ["potion", n, name] => _ = n.parse().map(|n| t.potions.insert(n, *name)),
                ["egg", n, name] => _ = n.parse().map(|n| t.eggs.insert(n, *name)),
                _ => {}
            }
        }
        t
    })
}

/// The damage value of each potion and spawn egg, the lowest of several.
pub(crate) fn by_damage() -> (HashMap<&'static str, i64>, HashMap<&'static str, i64>) {
    let turned = |m: &HashMap<i64, &'static str>| {
        let mut out: HashMap<&'static str, i64> = HashMap::new();
        for (n, name) in m {
            out.entry(*name).and_modify(|at| *at = (*at).min(*n)).or_insert(*n);
        }
        out
    };
    let t = tables();
    (turned(&t.potions), turned(&t.eggs))
}

fn string(s: &str) -> Tag {
    Tag::String(s.into())
}

fn list(items: Vec<Tag>) -> Tag {
    if items.is_empty() {
        return Tag::List(List::empty(TagKind::Compound));
    }
    Tag::List(List::from_items(items).unwrap_or_else(|_| List::empty(TagKind::Compound)))
}

fn number(c: &Compound, key: &str) -> Option<i64> {
    c.get(key).and_then(Tag::as_f64).map(|v| {
        #[allow(clippy::cast_possible_truncation)] // The game casts the number so.
        {
            v as i64
        }
    })
}

// ----- Chunks of before 1.2

/// Blocks in a chunk of before 1.2, 128 high.
const TALL: usize = 16 * 16 * 128;

/// A chunk of before 1.2, which kept its 128 layers whole, column by column,
/// as the sections 1.2 made of it, those with blocks only. `None` for a
/// chunk of sections. Biomes were no part of it: the game worked them out
/// from the seed.
pub(crate) fn layered(level: &Compound) -> Option<Compound> {
    let bytes = |key: &str, len: usize| match level.get(key) {
        Some(Tag::ByteArray(b)) if b.len() == len => Some(b.as_slice()),
        _ => None,
    };
    let blocks = bytes("Blocks", TALL)?;
    let place = |x: usize, y: usize, z: usize| (x * 16 + z) * 128 + y;
    let halves = ["Data", "BlockLight", "SkyLight"].map(|key| (key, bytes(key, TALL / 2)));
    let mut sections = Vec::new();
    for section in 0..8 {
        let cells = (0..4096).map(|i| (i & 15, section * 16 + (i >> 8), (i >> 4) & 15));
        let ids: Vec<i8> = cells.clone().map(|(x, y, z)| blocks[place(x, y, z)]).collect();
        if ids.iter().all(|&b| b == 0) {
            continue;
        }
        let mut out = Compound::new();
        out.insert("Y", Tag::Byte(i8::try_from(section).unwrap_or(0)));
        out.insert("Blocks", Tag::ByteArray(ids));
        for (key, from) in &halves {
            let mut to = vec![0u8; 2048];
            for (i, (x, y, z)) in cells.clone().enumerate() {
                let at = place(x, y, z);
                let byte = from.map_or(0, |f| f[at >> 1].cast_unsigned());
                let half = if at & 1 == 0 { byte & 15 } else { byte >> 4 };
                to[i >> 1] |= if i & 1 == 0 { half } else { half << 4 };
            }
            out.insert(*key, Tag::ByteArray(to.into_iter().map(u8::cast_signed).collect()));
        }
        sections.push(Tag::Compound(out));
    }
    let mut made = Compound::new();
    for (key, value) in level.iter() {
        if !matches!(key.as_str(), Some("Blocks" | "Data" | "BlockLight" | "SkyLight" | "HeightMap")) {
            made.insert(key.clone(), value.clone());
        }
    }
    made.insert("Sections", list(sections));
    Some(made)
}

// ----- Text

/// A line of a sign or a page of a book as strict JSON text, as the game's
/// `LegacyComponentDataFixUtils.rewriteFromLenient` makes it: what stands in
/// quotes, braces or brackets is read as JSON, however lenient (a line
/// `[Private]` is a list of one word); anything else is the words themselves.
/// Two lines it loses later, Cubit keeps: a bare number in a list (`[5.00]`),
/// which 1.21.5 drops, is a word here, and a list with an empty place
/// (`[a,]`) no version could show is the line as it stood.
pub(crate) fn strict_text(s: &str) -> String {
    let plain = |t: &str| Json::Object(vec![("text".to_owned(), Json::String(t.to_owned()))]).to_string();
    if s == "null" {
        return plain("");
    }
    let wrapped =
        [('"', '"'), ('{', '}'), ('[', ']')].iter().any(|(a, b)| s.starts_with(*a) && s.ends_with(*b));
    match cubit_json::parse_lenient_text(s) {
        Ok(json) if holds_null(&json) => plain(s),
        Ok(Json::String(t)) if wrapped => plain(&t),
        Ok(json) if wrapped => json.to_string(),
        _ => plain(s),
    }
}

/// Whether a null stands in a list within `json`.
pub(crate) fn holds_null(json: &Json) -> bool {
    match json {
        Json::Array(items) => items.iter().any(|j| *j == Json::Null || holds_null(j)),
        Json::Object(entries) => entries.iter().any(|(_, j)| holds_null(j)),
        _ => false,
    }
}

/// A line that [`strict_text`] made a list, as it stood on the sign: a copy
/// of `[Private]` keeps its brackets. `None` for any other text.
pub(crate) fn bracketed(json: &str) -> Option<String> {
    let Ok(Json::Array(items)) = cubit_json::parse(json.as_bytes()) else { return None };
    let words = items.iter().map(Json::as_str).collect::<Option<Vec<_>>>()?;
    let line = format!("[{}]", words.join(","));
    (strict_text(&line) == json).then_some(line)
}

// ----- Items

/// An item stack of `version` and everything in it.
pub fn item(it: &mut Compound, version: i32) {
    if version >= LAST {
        return;
    }
    let mut id = match it.get("id") {
        Some(Tag::String(s)) => s.to_string_lossy().into_owned(),
        // 102: by number before 1.8.
        Some(other) => match other.as_i64().and_then(legacy::item_by_number) {
            Some(name) => name.to_owned(),
            None => return,
        },
        None => return,
    };
    let mut damage = number(it, "Damage").unwrap_or(0);
    let mut tag = it.get_compound("tag").cloned();
    if version < 102 && id == "minecraft:potion" {
        // The damage value said which potion, and whether it is thrown.
        let kind = tables().potions.get(&(damage & 127)).copied().unwrap_or("minecraft:water");
        let t = tag.get_or_insert_with(Compound::new);
        if t.get_str("Potion").is_none() {
            t.insert("Potion", string(kind));
            if damage & 0x4000 == 0x4000 {
                "minecraft:splash_potion".clone_into(&mut id);
            }
        }
        damage = 0;
    }
    if version < 105 && id == "minecraft:spawn_egg" {
        let t = tag.get_or_insert_with(Compound::new);
        let mut entity = t.get_compound("EntityTag").cloned().unwrap_or_default();
        if let Some(kind) = tables().eggs.get(&(damage & 255)) {
            entity.insert("id", string(kind));
            t.insert("EntityTag", Tag::Compound(entity));
        }
        damage = 0;
    }
    if version < 165
        && id == "minecraft:written_book"
        && let Some(t) = tag.as_mut()
        && let Some(Tag::List(pages)) = t.get("pages").cloned()
    {
        let pages = pages
            .iter()
            .map(|p| match p {
                Tag::String(s) => string(&strict_text(&s.to_string_lossy())),
                other => other.clone(),
            })
            .collect();
        t.insert("pages", list(pages));
    }
    if version < 502 && id == "minecraft:cooked_fished" {
        "minecraft:cooked_fish".clone_into(&mut id);
    }
    // 804: a banner's colour is its damage value alone.
    if version < 804
        && id == "minecraft:banner"
        && let Some(base) =
            tag.as_ref().and_then(|t| t.get_compound("BlockEntityTag")).and_then(|b| number(b, "Base"))
    {
        damage = base & 15;
    }
    if version < 806
        && matches!(
            id.as_str(),
            "minecraft:potion"
                | "minecraft:splash_potion"
                | "minecraft:lingering_potion"
                | "minecraft:tipped_arrow"
        )
    {
        let t = tag.get_or_insert_with(Compound::new);
        if t.get_str("Potion").is_none() {
            t.insert("Potion", string("minecraft:water"));
        }
    }
    if version < 820 && id == "minecraft:totem" {
        "minecraft:totem_of_undying".clone_into(&mut id);
    }
    // 1125: beds had one colour, red, under the number white has since.
    if id == "minecraft:bed" && damage == 0 {
        damage = 14;
    }
    if let Some(t) = tag.as_mut() {
        if let Some(Tag::Compound(mut e)) = t.get("EntityTag").cloned() {
            entity(&mut e, version);
            t.insert("EntityTag", Tag::Compound(e));
        }
        if let Some(Tag::Compound(mut b)) = t.get("BlockEntityTag").cloned() {
            legacy::name_block_entity(&mut b, &id);
            block_entity(&mut b, version);
            t.insert("BlockEntityTag", Tag::Compound(b));
        }
    }
    it.insert("id", string(&id));
    it.insert("Damage", Tag::Short(i16::try_from(damage).unwrap_or(0)));
    if let Some(t) = tag {
        it.insert("tag", Tag::Compound(t));
    }
}

/// A player of `version` as a 1.12 player's data: what they carry, their
/// health and their UUID.
pub fn player(data: &mut Compound, version: i32) {
    if version < LAST {
        one_entity(data, version);
    }
}

/// Every item stack inside a compound, whatever holds it.
fn items_in(c: &mut Compound, version: i32) {
    fn visit(tag: &mut Tag, version: i32) {
        match tag {
            Tag::Compound(c) if c.contains_key("id") && c.contains_key("Count") => item(c, version),
            Tag::Compound(c) => items_in(c, version),
            Tag::List(l) if matches!(l.kind(), TagKind::Compound | TagKind::List) => {
                let items = l
                    .iter()
                    .map(|t| {
                        let mut t = t.clone();
                        visit(&mut t, version);
                        t
                    })
                    .collect();
                *l = List::from_items(items).unwrap_or_else(|_| l.clone());
            }
            _ => {}
        }
    }
    let mut out = Compound::new();
    for (k, v) in c.iter() {
        let mut v = v.clone();
        // Entities inside are done on their own.
        if !matches!(k.as_str(), Some("Passengers" | "Riding" | "SpawnData" | "SpawnPotentials")) {
            visit(&mut v, version);
        }
        out.insert(k.clone(), v);
    }
    *c = out;
}

// ----- Block entities

/// A block entity of `version`.
pub fn block_entity(c: &mut Compound, version: i32) {
    if version >= LAST {
        return;
    }
    let id = c.get_str("id").unwrap_or_default().to_owned();
    if version < 101 && matches!(id.as_str(), "Sign" | "minecraft:sign") {
        for key in ["Text1", "Text2", "Text3", "Text4"] {
            let line = c.get_str(key).unwrap_or_default().to_owned();
            c.insert(key, string(&strict_text(&line)));
        }
    }
    if matches!(id.as_str(), "MobSpawner" | "minecraft:mob_spawner") {
        spawner(c, version);
    }
    items_in(c, version);
}

/// 106: a spawner's entity by name beside its data, as one; then the entities themselves.
fn spawner(c: &mut Compound, version: i32) {
    if version < 106 {
        // What it spawns is known as an entity only from here on: older fixes pass it by.
        if let Some(id) = c.get_str("EntityId").map(str::to_owned) {
            let mut data = c.get_compound("SpawnData").cloned().unwrap_or_default();
            data.insert("id", string(if id.is_empty() { "Pig" } else { &id }));
            c.insert("SpawnData", Tag::Compound(data));
            c.remove("EntityId");
        }
        if let Some(Tag::List(potentials)) = c.get("SpawnPotentials").cloned() {
            let potentials = potentials
                .iter()
                .map(|p| match p {
                    Tag::Compound(p) => {
                        let mut p = p.clone();
                        if let Some(kind) = p.get_str("Type").map(str::to_owned) {
                            let mut e = p.get_compound("Properties").cloned().unwrap_or_default();
                            e.insert("id", string(&kind));
                            p.insert("Entity", Tag::Compound(e));
                            p.remove("Type");
                            p.remove("Properties");
                        }
                        Tag::Compound(p)
                    }
                    other => other.clone(),
                })
                .collect();
            c.insert("SpawnPotentials", list(potentials));
        }
    }
    let version = version.max(106);
    if let Some(Tag::Compound(mut e)) = c.get("SpawnData").cloned() {
        entity(&mut e, version);
        c.insert("SpawnData", Tag::Compound(e));
    }
    if let Some(Tag::List(potentials)) = c.get("SpawnPotentials").cloned() {
        let potentials = potentials
            .iter()
            .map(|p| match p {
                Tag::Compound(p) => {
                    let mut p = p.clone();
                    if let Some(Tag::Compound(mut e)) = p.get("Entity").cloned() {
                        entity(&mut e, version);
                        p.insert("Entity", Tag::Compound(e));
                    }
                    Tag::Compound(p)
                }
                other => other.clone(),
            })
            .collect();
        c.insert("SpawnPotentials", list(potentials));
    }
}

// ----- Entities

/// An entity of `version`, its riders with it. One that rode another
/// (`Riding`, before 1.9) becomes the one it rode, carrying it.
pub fn entity(e: &mut Compound, version: i32) {
    if version >= LAST {
        return;
    }
    // 135: the lowest of a stack holds the others.
    if version < 135 {
        while let Some(Tag::Compound(mut under)) = e.remove("Riding") {
            let deeper = under.remove("Riding");
            under.insert("Passengers", list(vec![Tag::Compound(std::mem::take(e))]));
            if let Some(deeper) = deeper {
                under.insert("Riding", deeper);
            }
            *e = under;
        }
    }
    one_entity(e, version);
    if let Some(Tag::List(riders)) = e.get("Passengers").cloned() {
        let riders = riders
            .iter()
            .map(|r| match r {
                Tag::Compound(r) => {
                    let mut r = r.clone();
                    entity(&mut r, version);
                    Tag::Compound(r)
                }
                other => other.clone(),
            })
            .collect();
        e.insert("Passengers", list(riders));
    }
}

fn one_entity(e: &mut Compound, version: i32) {
    let mut id = e.get_str("id").unwrap_or_default().to_owned();
    if version < 100 {
        equipment(e);
    }
    // 107: one kind of minecart each.
    if version < 107 && id == "Minecart" {
        match number(e, "Type").unwrap_or(0) {
            1 => "MinecartChest",
            2 => "MinecartFurnace",
            _ => "MinecartRideable",
        }
        .clone_into(&mut id);
        e.remove("Type");
    }
    if version < 108 {
        uuid(e);
    }
    if version < 109 {
        health(e);
    }
    if version < 110 && id == "EntityHorse" && !e.contains_key("SaddleItem") {
        if number(e, "Saddle").unwrap_or(0) != 0 {
            let mut saddle = Compound::new();
            saddle.insert("id", string("minecraft:saddle"));
            saddle.insert("Count", Tag::Byte(1));
            saddle.insert("Damage", Tag::Short(0));
            e.insert("SaddleItem", Tag::Compound(saddle));
        }
        e.remove("Saddle");
    }
    if version < 111 && matches!(id.as_str(), "Painting" | "ItemFrame") {
        hanging(e, id == "ItemFrame");
    }
    // Villagers take up food since 1.8, all of them.
    if version < 113 && id == "Villager" {
        e.insert("CanPickUpLoot", Tag::Byte(1));
    }
    if version < 113 {
        for (key, slots) in [("HandDropChances", 2), ("ArmorDropChances", 4)] {
            if let Some(Tag::List(l)) = e.get(key)
                && l.len() == slots
                && l.iter().all(|v| v.as_f64() == Some(0.0))
            {
                e.remove(key);
            }
        }
    }
    if version < 143 && id == "TippedArrow" {
        "Arrow".clone_into(&mut id);
    }
    if version < 147
        && id == "ArmorStand"
        && number(e, "Silent").unwrap_or(0) != 0
        && number(e, "Marker").unwrap_or(0) == 0
    {
        e.remove("Silent");
    }
    kinds(e, &mut id, version);
    if version < 808 && matches!(id.as_str(), "Shulker" | "minecraft:shulker") && !e.contains_key("Color") {
        e.insert("Color", Tag::Byte(10));
    }
    if !id.is_empty() {
        e.insert("id", string(&id));
    }
    if matches!(id.as_str(), "MinecartSpawner" | "minecraft:spawner_minecart") {
        spawner(e, version);
    }
    if let Some(Tag::Compound(mut held)) = e.get("TileEntityData").cloned() {
        block_entity(&mut held, version);
        e.insert("TileEntityData", Tag::Compound(held));
    }
    items_in(e, version);
}

/// 502 and 700 to 703: kinds a number told apart get names of their own.
/// The game leaves the numbers of guardians and skeletons in place.
fn kinds(e: &mut Compound, id: &mut String, version: i32) {
    let int = |v: i64| Tag::Int(i32::try_from(v).unwrap_or(0));
    if version < 502 && id == "Zombie" && number(e, "IsVillager").unwrap_or(0) != 0 {
        if !e.contains_key("ZombieType") {
            let profession = number(e, "VillagerProfession").filter(|p| (0..5).contains(p)).unwrap_or(0);
            e.insert("ZombieType", int(profession + 1));
        }
        e.remove("IsVillager");
        e.remove("VillagerProfession");
    }
    if version < 700 && id == "Guardian" && number(e, "Elder").unwrap_or(0) != 0 {
        "ElderGuardian".clone_into(id);
    }
    if version < 701 && id == "Skeleton" {
        match number(e, "SkeletonType") {
            Some(1) => "WitherSkeleton".clone_into(id),
            Some(2) => "Stray".clone_into(id),
            _ => {}
        }
    }
    if version < 702 && id == "Zombie" {
        match number(e, "ZombieType").unwrap_or(0) {
            p @ 1..=5 => {
                "ZombieVillager".clone_into(id);
                e.insert("Profession", int(p - 1));
            }
            6 => "Husk".clone_into(id),
            _ => {}
        }
        e.remove("ZombieType");
    }
    if version < 703 && id == "EntityHorse" {
        match number(e, "Type").unwrap_or(0) {
            1 => "Donkey",
            2 => "Mule",
            3 => "ZombieHorse",
            4 => "SkeletonHorse",
            _ => "Horse",
        }
        .clone_into(id);
        e.remove("Type");
    }
}

/// 100: what an entity held and wore in one list, as hands and armour.
fn equipment(e: &mut Compound) {
    if let Some(Tag::List(worn)) = e.remove("Equipment") {
        let mut worn: Vec<Tag> = worn.iter().cloned().collect();
        if !worn.is_empty() {
            let armour = worn.split_off(1);
            e.insert("HandItems", list(vec![worn.remove(0), Tag::Compound(Compound::new())]));
            if !armour.is_empty() {
                e.insert("ArmorItems", list(armour.into_iter().take(4).collect()));
            }
        }
    }
    if let Some(Tag::List(chances)) = e.remove("DropChances") {
        let mut chances = chances.iter().map(|v| {
            #[allow(clippy::cast_possible_truncation)] // Chances are stored as floats.
            {
                v.as_f64().unwrap_or(0.0) as f32
            }
        });
        let hand = chances.next().unwrap_or(0.0);
        e.insert("HandDropChances", list(vec![Tag::Float(hand), Tag::Float(0.0)]));
        let mut armour: Vec<Tag> = chances.take(4).map(Tag::Float).collect();
        armour.resize(4, Tag::Float(0.0));
        e.insert("ArmorDropChances", list(armour));
    }
}

/// 108: a UUID as text, as two numbers.
fn uuid(e: &mut Compound) {
    let Some(text) = e.get("UUID").and_then(|t| match t {
        Tag::String(s) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    }) else {
        return;
    };
    e.remove("UUID");
    let parts: Vec<&str> = text.split('-').collect();
    let groups: Option<Vec<u64>> = parts.iter().map(|p| u64::from_str_radix(p, 16).ok()).collect();
    if let Some([a, b, c, d, f]) = groups.as_deref() {
        let most = (a << 32) | ((b & 0xffff) << 16) | (c & 0xffff);
        let least = ((d & 0xffff) << 48) | (f & 0xffff_ffff_ffff);
        e.insert("UUIDMost", Tag::Long(most.cast_signed()));
        e.insert("UUIDLeast", Tag::Long(least.cast_signed()));
    }
}

/// 109: health as a float alone; 1.6 to 1.8 kept it twice.
fn health(e: &mut Compound) {
    #[allow(clippy::cast_possible_truncation)]
    let value = |t: &Tag| t.as_f64().map(|v| v as f32);
    let health = match (e.get("HealF").and_then(value), e.get("Health").and_then(value)) {
        (Some(f), _) | (None, Some(f)) => f,
        (None, None) => return,
    };
    e.remove("HealF");
    e.insert("Health", Tag::Float(health));
}

/// 111: which way a painting or an item frame looks, and the block it is on.
fn hanging(e: &mut Compound, frame: bool) {
    if e.contains_key("Facing") {
        return;
    }
    let facing = if let Some(d) = number(e, "Direction") {
        // `Direction` kept the block behind it; since, the block it is in.
        let d = d.rem_euclid(4);
        let [dx, dz] = [[0, 1], [-1, 0], [0, -1], [1, 0]][usize::try_from(d).unwrap_or(0)];
        for (key, by) in [("TileX", dx), ("TileY", 0), ("TileZ", dz)] {
            let v = number(e, key).unwrap_or(0) + by;
            e.insert(key, Tag::Int(i32::try_from(v).unwrap_or(0)));
        }
        e.remove("Direction");
        if frame && let Some(r) = number(e, "ItemRotation") {
            // Eight turns since 1.8, four before.
            e.insert("ItemRotation", Tag::Byte(i8::try_from(r * 2).unwrap_or(0)));
        }
        d
    } else {
        let d = number(e, "Dir").unwrap_or(0).rem_euclid(4);
        e.remove("Dir");
        d
    };
    e.insert("Facing", Tag::Byte(i8::try_from(facing).unwrap_or(0)));
}

/// 1125: a bed had no block entity; since, it has one for its colour.
#[must_use]
pub fn red_bed([x, y, z]: [i32; 3]) -> Compound {
    let mut c = Compound::new();
    c.insert("id", string("minecraft:bed"));
    for (key, v) in [("x", x), ("y", y), ("z", z)] {
        c.insert(key, Tag::Int(v));
    }
    c.insert("color", Tag::Short(14));
    c
}
