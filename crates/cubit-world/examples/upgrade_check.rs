//! Compares what Cubit makes of a world's chunks in a later version's form
//! with what that version makes of them itself: the world, and a copy a later
//! server opened with `--forceUpgrade`. Each block, each block entity and
//! each entity, its riders too, tag by tag, must be the same.
//!
//! A chunk from before 1.13 is first read as Cubit reads it
//! (`cubit_datafix::legacy::readable_chunk`, 1.13.2's form); from there, or
//! from the version that saved it, its data goes through `cubit_datafix` and
//! its blocks through the registry into the later version's. Entities are
//! read where each version keeps them, in the chunks or in files of their
//! own. A chunk 1.12 had not lit the game keeps as "empty", to make anew: it
//! is counted and left out, as Cubit shows what 1.12 kept there; so is a
//! chunk the game could not upgrade and left as it was.
//!
//! Two texts are the same when they read the same: JSON whatever the order
//! of its keys, and a component of nothing but `text` as the words alone.
//!
//! With `--shift`, each chunk of the first world is compared with the chunk
//! east of it in the second: the check must find differences (its negative
//! control).
//!
//!   cargo run --release -p cubit-world --example upgrade_check -- <world> <upgraded copy> [--shift]
//!
//! Prints one line per kind of difference with how often and where first,
//! then a summary; exits 1 when anything differs. `UPGRADE_FULL` prints all.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::Chunk;
use cubit_datafix::Report;
use cubit_json::Json;
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};

type Place = (&'static str, i32, i32);

/// Every chunk of one of the world's region folders (`region`, `entities`), in all dimensions.
fn chunks(world: &Path, kind: &str) -> BTreeMap<Place, NamedTag> {
    let mut out = BTreeMap::new();
    for (dimension, moved) in [("", "overworld"), ("DIM-1", "the_nether"), ("DIM1", "the_end")] {
        read_folder(&world.join(dimension).join(kind), dimension, &mut out);
        // Where 26.1 and later keep it.
        read_folder(&world.join("dimensions/minecraft").join(moved).join(kind), dimension, &mut out);
    }
    out
}

fn read_folder(dir: &Path, dimension: &'static str, out: &mut BTreeMap<Place, NamedTag>) {
    for path in cubit_anvil::region_paths(dir).unwrap_or_default() {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        let parts: Vec<&str> = name.split('.').collect();
        let [_, rx, rz, "mca"] = parts.as_slice() else { continue };
        let (rx, rz): (i32, i32) = (rx.parse().expect("x"), rz.parse().expect("z"));
        let Ok(region) = Region::open(&path) else { continue };
        let indices: Vec<ChunkIndex> = region.chunks().collect();
        for index in indices {
            let Ok(Some(stored)) = region.chunk(index) else { continue };
            let Ok(raw) = stored.decompress() else { continue };
            let Ok((doc, _)) = cubit_nbt::from_slice_prefix(&raw, Flavor::Java) else { continue };
            let (x, z) = (i32::try_from(index.x()).unwrap_or(0), i32::try_from(index.z()).unwrap_or(0));
            out.insert((dimension, rx * 32 + x, rz * 32 + z), doc);
        }
    }
}

/// The entities of a chunk of an entity file.
fn filed(doc: Option<&NamedTag>) -> (Vec<Compound>, i32) {
    let Some(root) = doc.and_then(|d| d.tag.as_compound()) else { return (Vec::new(), 0) };
    let version = root.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
    let items = root.get_list("Entities").map(List::items).unwrap_or_default();
    (items.iter().filter_map(Tag::as_compound).cloned().collect(), version)
}

/// Text as it reads: components in one form, whether kept as JSON or as tags.
fn plain(tag: &Tag) -> Tag {
    match tag {
        Tag::String(s) => {
            let s = s.to_string_lossy();
            let json =
                (s.starts_with('{') || s.starts_with('"')).then(|| cubit_json::parse(s.as_bytes()).ok());
            match json.flatten() {
                Some(Json::String(t)) => Tag::String(t.as_str().into()),
                Some(json) => match sorted_json(json) {
                    Json::Object(o) if matches!(o.as_slice(), [(k, Json::String(_))] if k == "text") => {
                        Tag::String(o[0].1.as_str().unwrap_or_default().into())
                    }
                    json => Tag::String(json.to_string().as_str().into()),
                },
                None => tag.clone(),
            }
        }
        Tag::Compound(c) => {
            let mut keys: Vec<_> = c.iter().collect();
            if let [(k, Tag::String(_))] = keys.as_slice()
                && matches!(k.as_str(), Some("text" | ""))
            {
                return plain(keys[0].1);
            }
            keys.sort_by_key(|(k, _)| k.to_string());
            let mut out = Compound::new();
            for (k, v) in keys {
                // Said of what is shown anyway.
                if k.as_str() != Some("hide_tooltip") || v.as_i64() != Some(0) {
                    out.insert(k.clone(), plain(v));
                }
            }
            Tag::Compound(out)
        }
        Tag::List(l) if !l.is_empty() => {
            let mut items: Vec<Tag> = l.items().iter().map(plain).collect();
            // Words among components are components too: a list holds one kind.
            if items.iter().any(|t| matches!(t, Tag::Compound(_))) {
                for t in items.iter_mut().filter(|t| matches!(t, Tag::String(_))) {
                    let mut c = Compound::new();
                    c.insert("text", std::mem::replace(t, Tag::Byte(0)));
                    *t = Tag::Compound(c);
                }
            }
            Tag::List(List::from_items(items).unwrap_or_else(|_| l.clone()))
        }
        Tag::Float(f) => Tag::Double(f64::from(*f)),
        // An empty list has no kind that counts.
        Tag::List(_) => Tag::List(List::empty(TagKind::End)),
        other => other.clone(),
    }
}

fn sorted_json(json: Json) -> Json {
    match json {
        Json::Object(mut o) => {
            o.sort_by(|a, b| a.0.cmp(&b.0));
            Json::Object(o.into_iter().map(|(k, v)| (k, sorted_json(v))).collect())
        }
        Json::Array(a) => Json::Array(a.into_iter().map(sorted_json).collect()),
        other => other,
    }
}

/// Tags the game's upgrade leaves in place unread, which Cubit takes out.
const LEFT_BEHIND: [&str; 25] = [
    "ArmorItems",
    "HandItems",
    "ArmorDropChances",
    "HandDropChances",
    "body_armor_item",
    "saddle",
    "CatType",
    "Fuse",
    "Trident",
    "Type",
    "Record",
    "TreasurePosX",
    "Riches",
    "Particle",
    "Equipment",
    "Sitting",
    "carried",
    "DisplayTile",
    "Block",
    "inTile",
    "Saddle",
    "Riding",
    "OwnerUUIDMost",
    "OwnerUUIDLeast",
    "carriedData",
];

/// Every place two tags are not alike, with what each has there.
fn unlike(path: &str, to: i32, ours: Option<&Tag>, game: Option<&Tag>, out: &mut Vec<String>) {
    if ours == game {
        return;
    }
    // What the game leaves behind of a form it no longer reads, beside the new one.
    let tag = path.rsplit('.').next().unwrap_or_default();
    // What a sensor is listening to at the moment it was saved: Cubit leaves it out of a copy.
    let left = LEFT_BEHIND.contains(&tag) || tag == "listener" || path.ends_with("potion.Potion");
    if ours.is_none() && left {
        return;
    }
    // A zombie villager of before 1.10 the game gives the job before its own: Cubit keeps the one it had.
    // So it does with one a spawner makes, at random.
    let spawned =
        path.starts_with("minecraft:mob_spawner.Spawn") && path.ends_with("VillagerData.profession");
    if path == "minecraft:zombie_villager.VillagerData.profession" || tag == "VillagerProfession" || spawned {
        return;
    }
    // Within `with` the game leaves a hover and a click in the form nothing reads since 1.21.5.
    if path.contains(".with[]") && matches!(tag, "hoverEvent" | "hover_event" | "clickEvent" | "click_event")
    {
        return;
    }
    // 1.13 wrote a sign's line nobody wrote as null, which the upgrade makes the word of: Cubit leaves it empty.
    if path.starts_with("minecraft:sign.") && game.and_then(Tag::as_str) == Some("null") {
        return;
    }
    // The same attribute: 1.16 reads a name without its namespace.
    let name =
        |t: Option<&Tag>| t.and_then(Tag::as_str).map(|s| s.trim_start_matches("minecraft:").to_owned());
    if (path.ends_with("Attributes[].Name") || tag == "AttributeName") && name(ours) == name(game) {
        return;
    }
    // A mob no later version has (1.2's `Monster`): the game leaves such a spawner in the form of
    // before 1.18, Cubit in today's; neither spawns anything.
    let unknown = |t: Option<&Tag>| {
        let id = t.and_then(Tag::as_compound).and_then(|c| c.get_str("id")).or(t.and_then(Tag::as_str));
        id.is_some_and(|id| !id.contains(':') && id.contains(|c: char| c.is_ascii_uppercase()))
    };
    if (path.ends_with("SpawnData.entity") && game.is_none() && unknown(ours))
        || (path.ends_with("SpawnData.id") && ours.is_none() && unknown(game))
    {
        return;
    }
    // The kind of block entity an item makes, which the item says too.
    if path.ends_with("BlockEntityTag.id") {
        return;
    }
    // 1.20.5 to 1.21.4 make every amount of a trade 1, and move the slots of a donkey's chest
    // twice; later versions do neither, and nor does Cubit.
    let faults = (3837..4325).contains(&to);
    let chest = ["donkey", "mule", "llama", "trader_llama"]
        .iter()
        .any(|k| path == format!("minecraft:{k}.Items[].Slot"));
    if faults && (chest || path.contains(".Offers.Recipes[].") && tag == "count") {
        return;
    }
    // Named for its block where a chunk of 1.13.0 or 1.13.1 is read (Stage), which knows the block.
    if path == "minecraft:trapped_chest.id" {
        return;
    }
    // An original, which is what a book without it is.
    if ours.is_none() && tag == "generation" && game.and_then(Tag::as_i64) == Some(0) {
        return;
    }
    // An owner that is nobody is none.
    if ours.is_none() && tag == "OwnerUUID" && game.and_then(Tag::as_str) == Some("") {
        return;
    }
    // A head of nobody, a place that is no number and an arrow in the air say nothing either way.
    let nobody =
        game.and_then(Tag::as_compound).is_some_and(|c| c.len() == 1 && c.get_str("name") == Some(""));
    let nan = |t: Option<&Tag>| matches!(t, Some(Tag::Double(v)) if v.is_nan());
    let in_air = ours.is_none() && tag == "inBlockState";
    if ours.is_none() && tag == "profile" && nobody || nan(ours) && nan(game) || in_air {
        return;
    }
    // A potion of 1.8 or older without a name or another tag: every version makes water of it,
    // and a thrown one one to drink. Cubit keeps what it was (crates/cubit-datafix/src/old.rs).
    let water =
        path.ends_with("potion_contents.potion") && game.and_then(Tag::as_str) == Some("minecraft:water");
    let drunk = ours.and_then(Tag::as_str) == Some("minecraft:splash_potion")
        && game.and_then(Tag::as_str) == Some("minecraft:potion");
    if water || drunk {
        return;
    }
    // 1.20.5 to 1.21.4 pass these items by, and then read nothing in them; Cubit brings them along.
    let passed_by =
        path.starts_with("minecraft:piglin.Inventory[]") || path.starts_with("minecraft:potion.Item");
    if passed_by && matches!(tag, "Count" | "count" | "tag" | "components") {
        return;
    }
    // A bare number in a list of text (a sign's `[26]`): the game's upgrade loses it, Cubit keeps the
    // word of it (crates/cubit-datafix/src/old.rs).
    let in_text = ["messages[]", "pages[]", "Text"].iter().any(|t| path.contains(t));
    if let (true, Some(Tag::List(a)), Some(Tag::List(b))) = (in_text, ours, game)
        && a.len() > b.len()
        && a.iter()
            .filter(|t| {
                !t.as_str().is_some_and(|s| s.parse::<f64>().is_ok() || matches!(s, "true" | "false"))
            })
            .eq(b.iter())
    {
        return;
    }
    // An item by its number in a world that names them (an editor's work): the game's upgrade
    // passes it by and it is lost, Cubit names it.
    let id = |t: Option<&Tag>| t.and_then(Tag::as_compound).and_then(|c| c.get("id").cloned());
    if matches!((id(ours), id(game)), (Some(Tag::String(_)), Some(Tag::Short(_) | Tag::Int(_)))) {
        return;
    }
    match (ours, game) {
        (Some(Tag::Compound(a)), Some(Tag::Compound(b))) => {
            let mut keys: Vec<String> = a.iter().chain(b.iter()).map(|(k, _)| k.to_string()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                unlike(&format!("{path}.{k}"), to, a.get(k.as_str()), b.get(k.as_str()), out);
            }
        }
        // A set: the game writes it in no order of its own.
        (Some(Tag::List(a)), Some(Tag::List(b)))
            if tag == "hidden_components"
                && a.len() == b.len()
                && a.iter().all(|x| b.iter().any(|y| x == y)) => {}
        (Some(Tag::List(a)), Some(Tag::List(b))) if a.len() == b.len() => {
            for (x, y) in a.items().iter().zip(b.items()) {
                unlike(&format!("{path}[]"), to, Some(x), Some(y), out);
            }
        }
        (a, b) => {
            let text =
                |t: Option<&Tag>| t.map_or("nothing".to_owned(), |t| short(&cubit_nbt::snbt::to_snbt(t)));
            out.push(format!("{path} {} where the game has {}", text(a), text(b)));
        }
    }
}

fn short(text: &str) -> String {
    let most = if std::env::var_os("UPGRADE_FULL").is_some() { usize::MAX } else { 160 };
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}

/// The kinds of difference met, how often, and the first place of each.
#[derive(Default)]
struct Differences(BTreeMap<String, (u64, String)>);

impl Differences {
    /// Counts a difference; those that differ only in a number's decimals are one kind.
    fn add(&mut self, what: String, (dimension, cx, cz): Place) {
        let mut kind = String::with_capacity(what.len());
        let mut decimals = None;
        for c in what.chars() {
            match (decimals, c) {
                (None, '.') => decimals = Some(0),
                (Some(n), c) if c.is_ascii_digit() => {
                    decimals = Some(n + 1);
                    if n >= 3 {
                        continue;
                    }
                }
                _ => decimals = None,
            }
            kind.push(c);
        }
        let what = kind;
        self.0.entry(what).or_insert_with(|| (0, format!("{dimension} {cx},{cz}").trim().to_owned())).0 += 1;
    }
}

fn compare_entities(mine: &[Compound], game: &[Compound], to: i32, place: Place, out: &mut Differences) {
    let uuid = |c: &Compound| {
        [c.get("UUID"), c.get("UUIDMost"), c.get("UUIDLeast")].map(|t| t.map(cubit_nbt::snbt::to_snbt))
    };
    if mine.len() != game.len() {
        out.add(format!("{} entities where the game has {}", mine.len(), game.len()), place);
    }
    for (n, g) in game.iter().enumerate() {
        // In the order stored, which an upgrade keeps; else by its UUID.
        let same = |m: &&Compound| uuid(m) == uuid(g);
        let Some(m) = mine.get(n).filter(same).or_else(|| mine.iter().find(same)).or(mine.get(n)) else {
            continue;
        };
        let mut found = Vec::new();
        let (a, b) = (plain(&Tag::Compound(m.clone())), plain(&Tag::Compound(g.clone())));
        unlike(g.get_str("id").unwrap_or("an entity"), to, Some(&a), Some(&b), &mut found);
        found.into_iter().for_each(|f| out.add(f, place));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let shift = args.iter().any(|a| a == "--shift");
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let [old, new] = paths.as_slice() else {
        eprintln!("usage: upgrade_check <world> <upgraded copy> [--shift]");
        std::process::exit(2);
    };
    let (old, new) = (Path::new(old), Path::new(new));
    let (old_files, new_files) = (chunks(old, "entities"), chunks(new, "entities"));
    let (old, new) = (chunks(old, "region"), chunks(new, "region"));
    let mut differences = Differences::default();
    // Whether a block of ours is the game's, once per pair met.
    let mut known: HashMap<(String, String, i32), bool> = HashMap::new();
    let (mut compared, mut blocks, mut remade, mut left) = (0u64, 0u64, 0u64, 0u64);
    let (mut held, mut lived) = (0u64, 0u64);
    for (&place, doc) in &old {
        let (dimension, cx, cz) = place;
        let theirs_at = if shift { (dimension, cx + 1, cz) } else { place };
        let Some(theirs) = new.get(&theirs_at) else {
            differences.add("a chunk the upgrade does not have".to_owned(), place);
            continue;
        };
        let ours = match cubit_datafix::legacy::readable_chunk(doc.clone()) {
            Ok(c) => c,
            Err(e) => {
                differences.add(format!("Cubit cannot read it: {e}"), place);
                continue;
            }
        };
        // A chunk the game could not upgrade it leaves as it was.
        let Ok(theirs) = Chunk::from_nbt(theirs.clone()) else {
            left += 1;
            continue;
        };
        // An upgrade that broke off leaves chunks half way, in the form of a snapshot of 1.13.
        if ours.data_version() == cubit_datafix::legacy::FLATTENED
            && theirs.data_version() < cubit_datafix::legacy::FLATTENED
        {
            left += 1;
            continue;
        }
        // A chunk 1.12 had not lit the game keeps as "empty", to make anew: Cubit shows what 1.12
        // kept. (Since 1.18 every older chunk is "empty" too, with the land under it still to make.)
        let deepened =
            |c: &Chunk| c.nbt().tag.as_compound().is_some_and(|r| r.contains_key("below_zero_retrogen"));
        if !deepened(&theirs)
            && theirs.status().is_some_and(|s| s.trim_start_matches("minecraft:") == "empty")
        {
            remade += 1;
            continue;
        }
        compared += 1;
        let (from, to) = (ours.data_version(), theirs.data_version());
        let air = cubit_chunk::BlockState::new("minecraft:air");
        let heights =
            |c: &Chunk| c.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y).collect::<Vec<_>>();
        let levels: Vec<i32> = heights(&ours).into_iter().chain(heights(&theirs)).collect();
        let (low, top) =
            (levels.iter().min().copied().unwrap_or(0), levels.iter().max().copied().unwrap_or(-1));
        // The game may make an unfinished chunk's land anew; its blocks say nothing.
        let top = if ours.is_finished() { top } else { low - 1 };
        for y in low * 16..(top + 1) * 16 {
            for z in 0..16 {
                for x in 0..16 {
                    let a = ours.block(x, y, z).unwrap_or(&air);
                    let b = theirs.block(x, y, z).unwrap_or(&air);
                    blocks += 1;
                    if a == b {
                        continue;
                    }
                    let same = *known.entry((a.to_string(), b.to_string(), from)).or_insert_with(|| {
                        cubit_world::clipboard::state_between(&cubit_registry::complete(a, from), from, to)
                            .is_some_and(|a| {
                                // A property its block lacks (WorldPainter's waterlogged grass) stays in
                                // the game's upgraded data, read as nothing; Cubit leaves it out.
                                let b = cubit_world::clipboard::state_for_version(b, to)
                                    .unwrap_or_else(|| b.clone());
                                cubit_registry::complete(&a, to) == cubit_registry::complete(&b, to)
                            })
                    });
                    // 1.13.2 makes air of a chest and a portal stored with no facing; later versions do not.
                    let lost = to == cubit_datafix::legacy::FLATTENED
                        && b.name == "minecraft:air"
                        && matches!(a.name.as_str(), "minecraft:chest" | "minecraft:nether_portal");
                    if !same && !lost {
                        differences.add(format!("block {a} where the game has {b}"), place);
                    }
                }
            }
        }
        let by_place = |c: &Chunk| -> BTreeMap<[i32; 3], Tag> {
            c.block_entities()
                .filter_map(|b| {
                    let mut nbt = b.nbt().clone();
                    cubit_datafix::block_entity(&mut nbt, c.data_version(), to, &mut Report::default());
                    // The game adds it on saving.
                    nbt.remove("keepPacked");
                    Some((b.position()?, plain(&Tag::Compound(nbt))))
                })
                .collect()
        };
        let (mine, game) = (by_place(&ours), by_place(&theirs));
        let id = |t: &Tag| t.as_compound().and_then(|c| c.get_str("id")).unwrap_or("?").to_owned();
        for (p, theirs) in &game {
            held += 1;
            match mine.get(p) {
                None => {
                    differences.add(format!("no block entity where the game has a {}", id(theirs)), place)
                }
                Some(m) => {
                    let mut found = Vec::new();
                    unlike(&id(theirs), to, Some(m), Some(theirs), &mut found);
                    found.into_iter().for_each(|f| differences.add(f, place));
                }
            }
        }
        // 26.x has no block entity for a bed.
        let gone = |m: &Tag| id(m) == "minecraft:bed" && to >= 4786;
        for (_, m) in mine.iter().filter(|(p, m)| !game.contains_key(*p) && !gone(m)) {
            differences.add(format!("a block entity the game does not have: {}", id(m)), place);
        }
        // A chunk of before 1.2 keeps no biomes: the game works them out from the seed.
        let biomes = |c: &Chunk| c.legacy_biomes().map(<[i32]>::to_vec).filter(|b| b.iter().any(|b| *b != 0));
        if to == cubit_datafix::legacy::FLATTENED
            && biomes(&ours).is_some()
            && biomes(&ours) != biomes(&theirs)
        {
            differences.add("biomes differ".to_owned(), place);
        }
        let entities = |c: &Chunk, files: &BTreeMap<Place, NamedTag>, at: &Place| -> Vec<Compound> {
            let (filed, saved_by) = filed(files.get(at));
            let mut own: Vec<(Compound, i32)> =
                c.entities().map(|e| (e.nbt().clone(), c.data_version())).collect();
            // An old chunk's own entities, which the game moves into the files as it loads the chunk.
            if own.is_empty()
                && let Some(l) = c.nbt().tag.as_compound().and_then(|r| r.get_list("entities"))
            {
                own.extend(
                    l.items().iter().filter_map(Tag::as_compound).map(|e| (e.clone(), c.data_version())),
                );
            }
            own.into_iter()
                .chain(filed.into_iter().map(|e| (e, saved_by)))
                .map(|(mut e, saved_by)| {
                    cubit_datafix::entity(&mut e, saved_by, to, &mut Report::default());
                    e
                })
                .collect()
        };
        let (mine, game) = (entities(&ours, &old_files, &place), entities(&theirs, &new_files, &theirs_at));
        lived += game.len() as u64;
        compare_entities(&mine, &game, to, place, &mut differences);
    }
    let total: u64 = differences.0.values().map(|(n, _)| n).sum();
    let mut ranked: Vec<(&String, &(u64, String))> = differences.0.iter().collect();
    ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
    let most = if std::env::var_os("UPGRADE_FULL").is_some() { usize::MAX } else { 60 };
    for (what, (n, first)) in ranked.into_iter().take(most) {
        println!("{n}\t{what}\t(first in chunk {first})");
    }
    println!("{remade} chunks the game makes anew and {left} it could not upgrade left out");
    println!(
        "{compared} chunks, {blocks} blocks, {held} block entities, {lived} entities compared; {total} differences"
    );
    std::process::exit(i32::from(total > 0));
}
