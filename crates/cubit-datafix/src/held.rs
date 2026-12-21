//! What blocks keep, in the form of each version: the steps of block
//! entities other than signs, banners and furnaces' names ([`crate::steps`]),
//! and the entities some hold (a spawner's, a hive's bees).
//!
//! Every form is the game's own, measured by `tools/gate/upgrade.mjs`.

use cubit_nbt::{Compound, Tag};

use crate::steps::{self, effect_id, effect_number, profile_down, profile_up, uuid_ints, uuid_of, uuid_text};
use crate::{Report, Span, list, string};

/// First data version of 1.18, which wrapped what a spawner spawns.
pub(crate) const V1_18: i32 = 2860;

fn is(data: &Compound, id: &str) -> bool {
    data.get_str("id").and_then(|i| i.strip_prefix("minecraft:")) == Some(id)
}

pub(crate) fn rename(data: &mut Compound, from: &str, to: &str) {
    if let Some(v) = data.remove(from) {
        data.insert(to, v);
    }
}

/// `{X, Y, Z}` under `from` as three ints under `to`, as 1.20.5 keeps a place.
pub(crate) fn place_up(data: &mut Compound, from: &str, to: &str) {
    if let Some(Tag::Compound(p)) = data.get(from)
        && let [Some(x), Some(y), Some(z)] =
            ["X", "Y", "Z"].map(|k| p.get_i64(k).and_then(|v| i32::try_from(v).ok()))
    {
        data.remove(from);
        data.insert(to, Tag::IntArray(vec![x, y, z]));
    }
}

/// [`place_up`] the other way.
pub(crate) fn place_down(data: &mut Compound, from: &str, to: &str) {
    if let Some(Tag::IntArray(p)) = data.get(to)
        && let [x, y, z] = p[..]
    {
        let mut c = Compound::new();
        for (key, v) in [("X", x), ("Y", y), ("Z", z)] {
            c.insert(key, Tag::Int(v));
        }
        data.remove(to);
        data.insert(from, Tag::Compound(c));
    }
}

// ----- 1.14: a village's chest

const VILLAGE_LOOT: [&str; 2] =
    ["minecraft:chests/village_blacksmith", "minecraft:chests/village/village_weaponsmith"];

fn renamed_loot(data: &mut Compound, [from, to]: [&str; 2]) {
    if data.get_str("LootTable") == Some(from) {
        data.insert("LootTable", string(to));
    }
}

pub(crate) fn loot_up(data: &mut Compound, _: &mut Report) {
    renamed_loot(data, VILLAGE_LOOT);
}

pub(crate) fn loot_down(data: &mut Compound, _: &mut Report) {
    renamed_loot(data, [VILLAGE_LOOT[1], VILLAGE_LOOT[0]]);
}

// ----- 1.16: UUIDs, jigsaws, recipes used

/// The head's owner and the conduit's prey by four ints; a jigsaw's fields by
/// new names; the recipes a furnace smelted as a map.
pub(crate) fn block_1_16_up(data: &mut Compound, _: &mut Report) {
    if is(data, "skull") {
        rename(data, "Owner", "SkullOwner");
        owner_id_up(data);
    } else if is(data, "conduit") {
        if let Some(Tag::Compound(mut prey)) = data.remove("target_uuid") {
            rename(&mut prey, "M", "TargetMost");
            rename(&mut prey, "L", "TargetLeast");
            steps::uuid_up(&mut prey, "Target");
            if let Some(v) = prey.remove("Target") {
                data.insert("Target", v);
            }
        }
    } else if is(data, "jigsaw") {
        if let Some(kind) = data.remove("attachement_type") {
            data.insert("name", kind.clone());
            data.insert("target", kind);
        }
        rename(data, "target_pool", "pool");
    } else if steps::is_furnace(data) {
        let n = data.remove("RecipesUsedSize").and_then(|t| t.as_i64()).unwrap_or(0);
        let mut used = Compound::new();
        for i in 0..n {
            let recipe = data.remove(format!("RecipeLocation{i}").as_str());
            let times = data.remove(format!("RecipeAmount{i}").as_str()).and_then(|t| t.as_i64());
            if let (Some(Tag::String(recipe)), Some(times)) = (recipe, times) {
                used.insert(recipe, Tag::Int(i32::try_from(times).unwrap_or(0)));
            }
        }
        if !data.contains_key("RecipesUsed") {
            data.insert("RecipesUsed", Tag::Compound(used));
        }
    }
}

pub(crate) fn block_1_16_down(data: &mut Compound, _: &mut Report) {
    if is(data, "skull") {
        owner_id_down(data);
        rename(data, "SkullOwner", "Owner");
    } else if is(data, "conduit") {
        steps::uuid_down(data, "Target");
        if let (Some(m), Some(l)) = (data.remove("TargetMost"), data.remove("TargetLeast")) {
            let mut prey = Compound::new();
            prey.insert("M", m);
            prey.insert("L", l);
            data.insert("target_uuid", Tag::Compound(prey));
        }
    } else if is(data, "jigsaw") {
        rename(data, "name", "attachement_type");
        data.remove("target");
        rename(data, "pool", "target_pool");
    } else if steps::is_furnace(data)
        && let Some(Tag::Compound(used)) = data.remove("RecipesUsed")
    {
        let mut n = 0i16;
        for (recipe, times) in used.iter() {
            data.insert(format!("RecipeLocation{n}").as_str(), Tag::String(recipe.clone()));
            data.insert(format!("RecipeAmount{n}").as_str(), times.clone());
            n += 1;
        }
        data.insert("RecipesUsedSize", Tag::Short(n));
    }
}

/// A head's `SkullOwner.Id`, text before 1.16, as four ints.
pub(crate) fn owner_id_up(tag: &mut Compound) {
    if let Some(Tag::Compound(owner)) = tag.get_mut("SkullOwner")
        && let Some(text) = owner.get_str("Id").map(str::to_owned)
    {
        owner.remove("Id");
        if let Ok(n) = u128::from_str_radix(&text.replace('-', ""), 16) {
            owner.insert("Id", uuid_ints(n));
        }
    }
}

pub(crate) fn owner_id_down(tag: &mut Compound) {
    if let Some(Tag::Compound(owner)) = tag.get_mut("SkullOwner")
        && let Some(n) = uuid_of(owner.get("Id"))
    {
        owner.insert("Id", string(uuid_text(n)));
    }
}

// ----- 1.18: spawners

fn spawns(data: &Compound) -> bool {
    is(data, "mob_spawner") || is(data, "spawner_minecart")
}

/// What a spawner spawns next under `entity`, and each of its choices under `data`.
pub(crate) fn spawner_up(data: &mut Compound, _: &mut Report) {
    if !spawns(data) {
        return;
    }
    let wrap = |entity: Tag| {
        let mut c = Compound::new();
        c.insert("entity", entity);
        Tag::Compound(c)
    };
    if let Some(Tag::Compound(next)) = data.get("SpawnData").cloned()
        && !next.contains_key("entity")
    {
        data.insert("SpawnData", wrap(Tag::Compound(next)));
    }
    if let Some(Tag::List(choices)) = data.get("SpawnPotentials").cloned() {
        let choices = choices.iter().filter_map(Tag::as_compound).map(|c| {
            let mut c = c.clone();
            if let Some(entity) = c.remove("Entity") {
                c.insert("data", wrap(entity));
            }
            rename(&mut c, "Weight", "weight");
            Tag::Compound(c)
        });
        data.insert("SpawnPotentials", list(choices.collect()));
    }
}

pub(crate) fn spawner_down(data: &mut Compound, report: &mut Report) {
    if !spawns(data) {
        return;
    }
    let mut unwrap = |spawn: &Compound| {
        if spawn.iter().any(|(k, _)| k.as_str() != Some("entity")) {
            report.lose("rules and equipment of a spawner");
        }
        spawn.get("entity").cloned()
    };
    if let Some(Tag::Compound(next)) = data.remove("SpawnData")
        && let Some(entity) = unwrap(&next)
    {
        data.insert("SpawnData", entity);
    }
    if let Some(Tag::List(choices)) = data.get("SpawnPotentials").cloned() {
        let mut down = Vec::new();
        for c in choices.iter().filter_map(Tag::as_compound) {
            let mut c = c.clone();
            if let Some(Tag::Compound(spawn)) = c.remove("data")
                && let Some(entity) = unwrap(&spawn)
            {
                c.insert("Entity", entity);
            }
            rename(&mut c, "weight", "Weight");
            down.push(Tag::Compound(c));
        }
        data.insert("SpawnPotentials", list(down));
    }
}

// ----- 1.20.2: beacons

const BEACON: [(&str, &str); 2] = [("Primary", "primary_effect"), ("Secondary", "secondary_effect")];

/// A beacon's effects by name.
pub(crate) fn beacon_up(data: &mut Compound, _: &mut Report) {
    if is(data, "beacon") {
        for (old, new) in BEACON {
            if let Some(name) = data.remove(old).and_then(|t| effect_id(t.as_i64()?)) {
                data.insert(new, string(name));
            }
        }
    }
}

pub(crate) fn beacon_down(data: &mut Compound, _: &mut Report) {
    if is(data, "beacon") {
        for (old, new) in BEACON {
            let number = data.remove(new).and_then(|t| effect_number(t.as_str()?)).unwrap_or(-1);
            data.insert(old, Tag::Int(number));
        }
    }
}

// ----- 1.20.5: profiles, hives, places

/// A bee's parts in a hive, before 1.20.5 and since.
const BEES: [[&str; 2]; 3] = [
    ["EntityData", "entity_data"],
    ["TicksInHive", "ticks_in_hive"],
    ["MinOccupationTicks", "min_ticks_in_hive"],
];

/// The bees of a hive, in a block or an item, by their names since 1.20.5.
pub(crate) fn bees_up(bees: &Tag) -> Tag {
    renamed_bees(bees, false)
}

pub(crate) fn bees_down(bees: &Tag) -> Tag {
    renamed_bees(bees, true)
}

fn renamed_bees(bees: &Tag, down: bool) -> Tag {
    let Tag::List(bees) = bees else { return bees.clone() };
    let bees = bees.iter().filter_map(Tag::as_compound).map(|bee| {
        let mut bee = bee.clone();
        for names in BEES {
            rename(&mut bee, names[usize::from(down)], names[usize::from(!down)]);
        }
        Tag::Compound(bee)
    });
    list(bees.collect())
}

pub(crate) fn block_1_20_5_up(data: &mut Compound, _: &mut Report) {
    if is(data, "skull") {
        let extra = data.remove("ExtraType");
        if let Some(owner) = data.remove("SkullOwner").or(extra) {
            let empty = owner.as_compound().is_some_and(Compound::is_empty) || owner.as_str() == Some("");
            if !empty {
                data.insert("profile", profile_up(&owner));
            }
        }
    } else if is(data, "beehive") {
        if let Some(bees) = data.remove("Bees") {
            data.insert("bees", bees_up(&bees));
        }
        place_up(data, "FlowerPos", "flower_pos");
    } else if is(data, "end_gateway") {
        place_up(data, "ExitPortal", "exit_portal");
    }
}

pub(crate) fn block_1_20_5_down(data: &mut Compound, _: &mut Report) {
    if is(data, "skull") {
        if let Some(Tag::Compound(p)) = data.remove("profile") {
            data.insert("SkullOwner", profile_down(&p));
        }
    } else if is(data, "beehive") {
        if let Some(bees) = data.remove("bees") {
            data.insert("Bees", bees_down(&bees));
        }
        place_down(data, "FlowerPos", "flower_pos");
    } else if is(data, "end_gateway") {
        place_down(data, "ExitPortal", "exit_portal");
    }
}

// ----- 1.21.2: locks

/// What opens a locked container: the name of the item before 1.21.2, an item like it since.
pub(crate) fn lock_up(lock: &Tag) -> Option<Tag> {
    let name = lock.as_str().filter(|s| !s.is_empty())?;
    let mut named = Compound::new();
    named.insert("minecraft:custom_name", string(cubit_json::Json::String(name.to_owned()).to_string()));
    let mut lock = Compound::new();
    lock.insert("components", Tag::Compound(named));
    Some(Tag::Compound(lock))
}

pub(crate) fn lock_down(lock: &Tag) -> Option<Tag> {
    let name = lock.as_compound()?.get_compound("components")?.get_str("minecraft:custom_name")?;
    match cubit_json::parse(name.as_bytes()).ok()? {
        cubit_json::Json::String(s) => Some(string(s)),
        other => other.get("text")?.as_str().map(string),
    }
}

pub(crate) fn block_lock_up(data: &mut Compound, _: &mut Report) {
    if let Some(lock) = data.remove("Lock").and_then(|l| lock_up(&l)) {
        data.insert("lock", lock);
    }
}

pub(crate) fn block_lock_down(data: &mut Compound, report: &mut Report) {
    if let Some(lock) = data.remove("lock") {
        match lock_down(&lock) {
            Some(lock) => _ = data.insert("Lock", lock),
            None => report.lose("a lock that asks for more than an item's name"),
        }
    }
}

/// 1.21.5: the name a lock asks for as NBT text.
pub(crate) fn lock_text(lock: Option<&mut Tag>, f: fn(&Tag) -> Tag) {
    if let Some(Tag::Compound(lock)) = lock
        && let Some(Tag::Compound(c)) = lock.get_mut("components")
        && let Some(name) = c.get("minecraft:custom_name")
    {
        let name = f(name);
        c.insert("minecraft:custom_name", name);
    }
}

// ----- 1.21: jukeboxes

/// How long a record has played, alone.
pub(crate) fn jukebox_up(data: &mut Compound, _: &mut Report) {
    if is(data, "jukebox") {
        // Of a record that has stopped too, as the game does.
        let [_, start, now] = ["IsPlaying", "RecordStartTick", "TickCount"]
            .map(|k| data.remove(k).and_then(|t| t.as_i64()).unwrap_or(0));
        if now > start {
            data.insert("ticks_since_song_started", Tag::Long(now - start));
        }
    }
}

pub(crate) fn jukebox_down(data: &mut Compound, _: &mut Report) {
    if is(data, "jukebox")
        && let Some(played) = data.remove("ticks_since_song_started")
    {
        data.insert("IsPlaying", Tag::Byte(1));
        data.insert("RecordStartTick", Tag::Long(0));
        data.insert("TickCount", played);
    }
}

// ----- 26.3: decorated pots

/// A pot's sides in the order they were listed.
const SIDES: [&str; 4] = ["back", "left", "right", "front"];
const PLAIN_SIDE: &str = "minecraft:brick";

/// A pot's sides by name, each an item; one left out is brick.
pub(crate) fn sides_up(sherds: Option<&Tag>) -> Tag {
    let listed: Vec<&str> = match sherds {
        Some(Tag::List(l)) => l.iter().filter_map(Tag::as_str).collect(),
        _ => Vec::new(),
    };
    let mut sides = Compound::new();
    for (i, side) in SIDES.iter().enumerate() {
        let mut item = Compound::new();
        item.insert("id", string(listed.get(i).copied().unwrap_or(PLAIN_SIDE)));
        sides.insert(*side, Tag::Compound(item));
    }
    Tag::Compound(sides)
}

pub(crate) fn sides_down(sides: &Tag) -> Tag {
    let Tag::Compound(sides) = sides else { return sides.clone() };
    let listed = SIDES.iter().map(|side| {
        let id = match sides.get(side) {
            Some(Tag::Compound(item)) => item.get_str("id"),
            Some(item) => item.as_str(),
            None => None,
        };
        string(id.unwrap_or(PLAIN_SIDE))
    });
    list(listed.collect())
}

pub(crate) fn pot_up(data: &mut Compound, _: &mut Report) {
    if is(data, "decorated_pot") {
        let sides = sides_up(data.get("sherds"));
        data.insert("sherds", sides);
    }
}

pub(crate) fn pot_down(data: &mut Compound, _: &mut Report) {
    if is(data, "decorated_pot")
        && let Some(sides) = data.get("sherds").map(sides_down)
    {
        data.insert("sherds", sides);
    }
}

// ----- Entities inside

/// Brings the entities a block, a minecart or a hive as an item holds into
/// the form of `span.to`, wherever the version of `span.from` keeps them.
pub(crate) fn entities_inside(data: &mut Compound, span: Span, report: &mut Report) {
    let one = |spawn: &mut Tag, report: &mut Report| {
        let Tag::Compound(c) = spawn else { return };
        if let Some(Tag::Compound(inner)) = c.get_mut("entity") {
            with_riders(inner, span, report);
        } else if c.contains_key("id") {
            with_riders(c, span, report);
        }
    };
    if spawns(data) {
        if let Some(next) = data.get_mut("SpawnData") {
            one(next, report);
        }
        each(data, "SpawnPotentials", |c| {
            for key in ["Entity", "data"] {
                if let Some(spawn) = c.get_mut(key) {
                    one(spawn, report);
                }
            }
        });
    }
    for (key, inside) in [("Bees", "EntityData"), ("bees", "entity_data"), ("minecraft:bees", "entity_data")]
    {
        each(data, key, |bee| {
            if let Some(Tag::Compound(e)) = bee.get_mut(inside) {
                steps::entity(e, span, report);
            }
        });
    }
}

/// An entity held in other data, and those riding it; the items of all of
/// them are converted with what holds them.
fn with_riders(e: &mut Compound, span: Span, report: &mut Report) {
    each(e, "Passengers", |rider| with_riders(rider, span, report));
    steps::entity(e, span, report);
}

/// Changes each compound of a list in place.
fn each(data: &mut Compound, key: &str, mut change: impl FnMut(&mut Compound)) {
    if let Some(Tag::List(l)) = data.get(key).cloned() {
        let mut items: Vec<Tag> = l.iter().cloned().collect();
        for t in &mut items {
            if let Tag::Compound(c) = t {
                change(c);
            }
        }
        data.insert(key, list(items));
    }
}
