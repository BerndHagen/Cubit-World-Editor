//! Block entities converted between the editions: what a chest, a sign, a
//! banner, a lectern, a furnace or a spawner holds.
//!
//! A Java block entity becomes the record the Bedrock server makes for its
//! block when placed ([`cubit_registry::bedrock::block_entity_of_java`]),
//! with what it holds set; a Bedrock record becomes the Java block entity
//! of its block, Java's server's own for a placed one, with what it holds.
//! What the block's state decides (a bed's colour, a chest's pair) is
//! [`crate::block_data`]'s, which writing applies over the record.
//!
//! Where each game keeps what, as the games showed it (`tools/registry/
//! bedrock-block-entities.mjs`, and the Bedrock server through its Script
//! API): container slots are the same in both, but a brewing stand's are
//! not (Java's bottles 0 to 2, ingredient 3; Bedrock's ingredient 0,
//! bottles 1 to 3; fuel 4 in both); a sign's lines are Bedrock's one text,
//! its colour a number for each dye ([`SIGN_COLOURS`], as the game stores
//! the dyes); a lectern's book, a jukebox's record, a campfire's four
//! items, a decorated pot's item, a spawner's mob, a beacon's
//! effects by number. A banner's patterns go by the short names both games
//! used before Java 1.20.5 named them in full ([`PATTERNS`]), which
//! Bedrock keeps.
//!
//! What either keeps that the other cannot, or that Cubit does not convert
//! (a bee in a hive, a chiseled bookshelf's books, a decorated pot's sherds,
//! which Bedrock does away with as Java names them, a player head's skin), is
//! named in `left_out` where it differs from what the game makes for a
//! placed block.

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

use crate::convert::{bedrock_stack, java_stack, plain_text};

/// Java's dye colours by number, and the number Bedrock stores for a sign's
/// text of that dye (the game's, set through its Script API).
pub const SIGN_COLOURS: [(&str, i32); 16] = [
    ("white", -986_896),
    ("orange", -425_955),
    ("magenta", -3_715_395),
    ("light_blue", -12_930_086),
    ("yellow", -75_715),
    ("lime", -8_337_633),
    ("pink", -816_214),
    ("gray", -12_103_854),
    ("light_gray", -6_447_721),
    ("cyan", -15_295_332),
    ("purple", -7_785_800),
    ("blue", -12_827_478),
    ("brown", -8_170_446),
    ("green", -10_585_066),
    ("red", -5_231_066),
    ("black", -14_869_215),
];
/// A sign's text never dyed: Java's black, Bedrock's black without a dye.
pub const UNDYED: i32 = -16_777_216;

/// Banner patterns: Java's names and the short names both games used.
pub const PATTERNS: [(&str, &str); 43] = [
    ("square_bottom_left", "bl"),
    ("square_bottom_right", "br"),
    ("square_top_left", "tl"),
    ("square_top_right", "tr"),
    ("stripe_bottom", "bs"),
    ("stripe_top", "ts"),
    ("stripe_left", "ls"),
    ("stripe_right", "rs"),
    ("stripe_center", "cs"),
    ("stripe_middle", "ms"),
    ("stripe_downright", "drs"),
    ("stripe_downleft", "dls"),
    ("small_stripes", "ss"),
    ("cross", "cr"),
    ("straight_cross", "sc"),
    ("triangle_bottom", "bt"),
    ("triangle_top", "tt"),
    ("triangles_bottom", "bts"),
    ("triangles_top", "tts"),
    ("diagonal_left", "ld"),
    ("diagonal_up_right", "rd"),
    ("diagonal_up_left", "lud"),
    ("diagonal_right", "rud"),
    ("circle", "mc"),
    ("rhombus", "mr"),
    ("half_vertical", "vh"),
    ("half_horizontal", "hh"),
    ("half_vertical_right", "vhr"),
    ("half_horizontal_bottom", "hhb"),
    ("border", "bo"),
    ("curly_border", "cbo"),
    ("gradient", "gra"),
    ("gradient_up", "gru"),
    ("bricks", "bri"),
    ("globe", "glb"),
    ("creeper", "cre"),
    ("skull", "sku"),
    ("flower", "flo"),
    ("mojang", "moj"),
    ("piglin", "pig"),
    ("flow", "flw"),
    ("guster", "gus"),
    ("base", "b"),
];

/// Ticks a campfire cooks an item for: every vanilla campfire recipe's.
const CAMPFIRE_COOKING_TIME: i32 = 600;

/// A beacon's effects: Java's names and Bedrock's numbers.
const BEACON_EFFECTS: [(&str, i32); 6] = [
    ("speed", 1),
    ("haste", 3),
    ("strength", 5),
    ("jump_boost", 8),
    ("regeneration", 10),
    ("resistance", 11),
];

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn parsed(snbt: &str) -> Compound {
    match cubit_nbt::snbt::parse(snbt) {
        Ok(Tag::Compound(c)) => c,
        _ => Compound::new(),
    }
}

fn list(items: Vec<Tag>, kind: TagKind) -> Tag {
    Tag::List(List::from_items(items).unwrap_or(List::empty(kind)))
}

fn compounds_in<'a>(c: &'a Compound, key: &str) -> impl Iterator<Item = &'a Compound> {
    c.get_list(key).into_iter().flat_map(List::iter).filter_map(Tag::as_compound)
}

fn int(c: &Compound, key: &str) -> Option<i32> {
    c.get_i64(key).and_then(|n| i32::try_from(n).ok())
}

fn short_tag(n: i64) -> Tag {
    Tag::Short(i16::try_from(n.clamp(i64::from(i16::MIN), i64::from(i16::MAX))).unwrap_or(0))
}

/// Whether a value says nothing: zero, false, empty.
fn says_nothing(v: &Tag) -> bool {
    match v {
        Tag::Float(f) => *f == 0.0,
        Tag::Double(d) => *d == 0.0,
        Tag::String(s) => s.to_string_lossy().is_empty(),
        Tag::List(l) => l.is_empty(),
        Tag::IntArray(a) => a.is_empty(),
        Tag::Compound(c) => c.is_empty() || c.iter().all(|(_, v)| says_nothing(v)),
        t => t.as_i64() == Some(0),
    }
}

/// A Java container's stacks as Bedrock's `Items`, slot `s` moved to `slot(s)`.
fn bedrock_items(j: &Compound, slot: impl Fn(i64) -> i64, left_out: &mut Vec<String>) -> Tag {
    let items: Vec<Tag> = j
        .get_list("Items")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .filter_map(|item| {
            let mut s = bedrock_stack(item, left_out)?;
            crate::players::put_sorted(
                &mut s,
                "Slot",
                Tag::Byte(i8::try_from(slot(item.get_i64("Slot")?)).ok()?),
            );
            Some(Tag::Compound(s))
        })
        .collect();
    list(items, TagKind::Compound)
}

/// Bedrock's `Items` as a Java container's, slot `s` moved to `slot(s)`.
fn java_items(b: &Compound, slot: impl Fn(i64) -> i64, left_out: &mut Vec<String>) -> Tag {
    let items: Vec<Tag> = b
        .get_list("Items")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .filter(|s| s.get_i64("Count").unwrap_or(0) > 0)
        .filter_map(|item| {
            let mut s = java_stack(item, left_out)?;
            s.insert("Slot", Tag::Byte(i8::try_from(slot(item.get_i64("Slot")?)).ok()?));
            Some(Tag::Compound(s))
        })
        .collect();
    list(items, TagKind::Compound)
}

/// A brewing stand's slots: Java's and Bedrock's for the same place.
const BREWING: [(i64, i64); 5] = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 4)];

/// A Java loot table as Bedrock names it, and back.
fn bedrock_loot_table(java: &str) -> String {
    format!("loot_tables/{}.json", short(java))
}
fn java_loot_table(bedrock: &str) -> Option<String> {
    let path = bedrock.strip_prefix("loot_tables/")?.strip_suffix(".json")?;
    Some(format!("minecraft:{path}"))
}

/// A Java sign side as Bedrock's: its four lines one text, its colour, its glow.
fn bedrock_sign_side(j: &Compound, side: &mut Compound, left_out: &mut Vec<String>) {
    let mut styled = false;
    let mut lines: Vec<String> = j
        .get_list("messages")
        .into_iter()
        .flat_map(List::iter)
        .map(|m| {
            let (text, s) = plain_text(m);
            styled |= s;
            text
        })
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if styled {
        left_out.push("the style of a sign's text".to_owned());
    }
    side.insert("Text", Tag::String(lines.join("\n").as_str().into()));
    let colour = j.get_str("color").unwrap_or("black");
    let number = if colour == "black" {
        UNDYED
    } else {
        SIGN_COLOURS.iter().find(|(c, _)| *c == colour).map_or(UNDYED, |(_, n)| *n)
    };
    side.insert("SignTextColor", Tag::Int(number));
    side.insert("IgnoreLighting", Tag::Byte(i8::from(j.get_i64("has_glowing_text") == Some(1))));
}

/// A Bedrock sign side as Java's.
fn java_sign_side(b: &Compound, left_out: &mut Vec<String>) -> Compound {
    let text = b.get_str("Text").unwrap_or_default();
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if lines.len() > 4 {
        left_out.push("a sign's lines past its fourth".to_owned());
        lines.truncate(4);
    }
    lines.resize(4, String::new());
    let number = int(b, "SignTextColor").unwrap_or(UNDYED);
    let colour = if number == UNDYED {
        "black"
    } else {
        SIGN_COLOURS.iter().find(|(_, n)| *n == number).map_or_else(
            || {
                left_out.push("a sign's colour no dye gives".to_owned());
                "black"
            },
            |(c, _)| c,
        )
    };
    let mut side = Compound::new();
    side.insert("has_glowing_text", Tag::Byte(i8::from(b.get_i64("IgnoreLighting") == Some(1))));
    side.insert("color", Tag::String(colour.into()));
    side.insert(
        "messages",
        list(lines.iter().map(|l| Tag::String(l.as_str().into())).collect(), TagKind::String),
    );
    side
}

// ----- Java to Bedrock

/// The Bedrock record for the Java block entity `j` of the block `java` at
/// `at`; `None` where Bedrock keeps none for the block (named).
pub fn bedrock_block_entity(
    java: &BlockState,
    j: &Compound,
    at: [i32; 3],
    left_out: &mut Vec<String>,
) -> Option<Compound> {
    let kind = table::block_entity_of_java(&java.name)?;
    let java_id = j.get_str("id").unwrap_or(kind.java_id);
    let Some(template) = kind.bedrock else {
        if j.iter()
            .any(|(k, v)| !matches!(k.to_string_lossy().as_ref(), "id" | "x" | "y" | "z") && !says_nothing(v))
        {
            left_out.push(format!("{java_id}, which Bedrock has not"));
        }
        return None;
    };
    let mut b = parsed(template);
    let id = b.get_str("id").unwrap_or_default().to_owned();
    let mut handled: Vec<&str> = vec!["id", "x", "y", "z", "components", "keepPacked"];
    if let Some(name) = j.get("CustomName") {
        let (text, styled) = plain_text(name);
        if styled {
            left_out.push(format!("the style of a {} name", short(java_id)));
        }
        b.insert("CustomName", Tag::String(text.as_str().into()));
        handled.push("CustomName");
    }
    if let Some(loot) = j.get_str("LootTable") {
        b.insert("LootTable", Tag::String(bedrock_loot_table(loot).as_str().into()));
        if let Some(seed) = j.get_i64("LootTableSeed") {
            b.insert("LootTableSeed", Tag::Int(i32::try_from(seed & 0x7fff_ffff).unwrap_or(0)));
        }
        handled.extend(["LootTable", "LootTableSeed"]);
    }
    match id.as_str() {
        "Chest" | "Barrel" | "ShulkerBox" | "Hopper" | "Dispenser" | "Dropper" => {
            b.insert("Items", bedrock_items(j, |s| s, left_out));
            handled.push("Items");
            if id == "Hopper"
                && let Some(n) = j.get_i64("TransferCooldown")
            {
                b.insert("TransferCooldown", Tag::Int(i32::try_from(n).unwrap_or(0)));
                handled.push("TransferCooldown");
            }
        }
        "Crafter" => {
            b.insert("Items", bedrock_items(j, |s| s, left_out));
            // Java's locked slots by number, Bedrock's as bits.
            let bits = match j.get("disabled_slots") {
                Some(Tag::IntArray(a)) => {
                    a.iter().filter(|n| (0..9).contains(*n)).fold(0i16, |m, n| m | (1 << n))
                }
                _ => 0,
            };
            b.insert("disabled_slots", Tag::Short(bits));
            handled.extend(["Items", "disabled_slots", "crafting_ticks_remaining", "triggered"]);
        }
        "Furnace" | "BlastFurnace" | "Smoker" => {
            b.insert("Items", bedrock_items(j, |s| s, left_out));
            for (java_key, bedrock_key) in [
                ("cooking_time_spent", "CookTime"),
                ("lit_time_remaining", "BurnTime"),
                ("lit_total_time", "BurnDuration"),
            ] {
                if let Some(n) = j.get_i64(java_key) {
                    b.insert(bedrock_key, short_tag(n));
                }
            }
            handled.extend([
                "Items",
                "cooking_time_spent",
                "lit_time_remaining",
                "lit_total_time",
                "cooking_total_time",
                "RecipesUsed",
            ]);
        }
        "BrewingStand" => {
            b.insert(
                "Items",
                bedrock_items(
                    j,
                    |s| BREWING.iter().find(|(js, _)| *js == s).map_or(s, |(_, bs)| *bs),
                    left_out,
                ),
            );
            if let Some(n) = j.get_i64("BrewTime") {
                b.insert("CookTime", short_tag(n));
            }
            if let Some(n) = j.get_i64("Fuel") {
                // Java counts blaze powder's uses left; Bedrock the same, each powder 20.
                b.insert("FuelAmount", short_tag(n));
                b.insert("FuelTotal", short_tag(if n > 0 { 20 } else { 0 }));
            }
            handled.extend([
                "Items",
                "BrewTime",
                "Fuel",
                "speed_multiplier",
                "total_brew_time",
                "total_fuel",
            ]);
        }
        "Sign" | "HangingSign" => {
            for (java_key, bedrock_key) in [("front_text", "FrontText"), ("back_text", "BackText")] {
                if let (Some(side), Some(mut target)) =
                    (j.get_compound(java_key), b.get_compound(bedrock_key).cloned())
                {
                    bedrock_sign_side(side, &mut target, left_out);
                    b.insert(bedrock_key, Tag::Compound(target));
                }
            }
            b.insert("IsWaxed", Tag::Byte(i8::from(j.get_i64("is_waxed") == Some(1))));
            handled.extend(["front_text", "back_text", "is_waxed"]);
        }
        "Banner" => {
            if crate::item_data::is_ominous(compounds_in(j, "patterns")) {
                crate::players::put_sorted(&mut b, "Type", Tag::Int(1));
            } else {
                let patterns = crate::item_data::bedrock_patterns(compounds_in(j, "patterns"), left_out);
                if !patterns.is_empty() {
                    let patterns = patterns.into_iter().map(Tag::Compound).collect();
                    crate::players::put_sorted(&mut b, "Patterns", list(patterns, TagKind::Compound));
                }
            }
            handled.push("patterns");
        }
        "Lectern" => {
            if let Some(book) = j.get_compound("Book").and_then(|s| bedrock_stack(s, left_out)) {
                let pages = book
                    .get_compound("tag")
                    .and_then(|t| t.get_list("pages"))
                    .map_or(1, |p| i32::try_from(p.len()).unwrap_or(1).max(1));
                b.insert("book", Tag::Compound(book));
                b.insert("hasBook", Tag::Byte(1));
                b.insert("page", Tag::Int(int(j, "Page").unwrap_or(0)));
                b.insert("totalPages", Tag::Int(pages));
                b = sorted(&b);
            }
            handled.extend(["Book", "Page"]);
        }
        "Jukebox" => {
            if let Some(record) = j.get_compound("RecordItem").and_then(|s| bedrock_stack(s, left_out)) {
                crate::players::put_sorted(&mut b, "RecordItem", Tag::Compound(record));
            }
            handled.extend(["RecordItem", "ticks_since_song_started"]);
        }
        "Campfire" => {
            for item in j.get_list("Items").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
                let Some(slot) = item.get_i64("Slot").filter(|s| (0..4).contains(s)) else { continue };
                if let Some(stack) = bedrock_stack(item, left_out) {
                    crate::players::put_sorted(&mut b, &format!("Item{}", slot + 1), Tag::Compound(stack));
                }
            }
            if let Some(Tag::IntArray(times)) = j.get("CookingTimes") {
                for (n, t) in times.iter().take(4).enumerate() {
                    b.insert(format!("ItemTime{}", n + 1).as_str(), Tag::Int(*t));
                }
            }
            handled.extend(["Items", "CookingTimes", "CookingTotalTimes"]);
        }
        "EndGateway" => {
            if let Some(age) = j.get_i64("Age") {
                b.insert("Age", Tag::Int(i32::try_from(age).unwrap_or(i32::MAX)));
            }
            if let Some(Tag::IntArray(exit)) = j.get("exit_portal") {
                b.insert("ExitPortal", list(exit.iter().map(|v| Tag::Int(*v)).collect(), TagKind::Int));
            }
            // Bedrock looks for ground around every exit, as Java does without ExactTeleport.
            handled.extend(["Age", "exit_portal", "ExactTeleport"]);
        }
        "DecoratedPot" => {
            if let Some(item) = j.get_compound("item").and_then(|s| bedrock_stack(s, left_out)) {
                b.insert("item", Tag::Compound(item));
            }
            // Bedrock does away with sherds written as Java names them, and how it keeps them is not known.
            // Java keeps them by side (`back`, `left`, `right`, `front`), a side without one plain brick.
            if j.get_compound("sherds")
                .is_some_and(|c| c.iter().any(|(_, s)| s.as_str() != Some("minecraft:brick")))
            {
                left_out.push("a decorated pot's sherds".to_owned());
            }
            handled.extend(["item", "sherds", "LootTable", "LootTableSeed"]);
        }
        "MobSpawner" => {
            let mob = j
                .get_compound("SpawnData")
                .and_then(|d| d.get_compound("entity"))
                .and_then(|e| e.get_str("id"));
            if let Some(mob) = mob {
                match table::entity_of_java(mob).and_then(|t| t.bedrock) {
                    Some(bedrock) => b.insert("EntityIdentifier", Tag::String(bedrock.into())),
                    None => {
                        left_out.push(format!("spawner of {mob}, which Bedrock has not"));
                        None
                    }
                };
            }
            for key in [
                "Delay",
                "MinSpawnDelay",
                "MaxSpawnDelay",
                "SpawnCount",
                "MaxNearbyEntities",
                "RequiredPlayerRange",
                "SpawnRange",
            ] {
                if let Some(n) = j.get_i64(key) {
                    b.insert(key, short_tag(n));
                }
                handled.push(key);
            }
            // Java lists the spawner's own mob among those it may spawn; other mobs Bedrock's spawner has no room for.
            let others = j
                .get_list("SpawnPotentials")
                .into_iter()
                .flat_map(List::iter)
                .filter_map(Tag::as_compound)
                .filter(|p| {
                    p.get_compound("data")
                        .and_then(|d| d.get_compound("entity"))
                        .and_then(|e| e.get_str("id"))
                        != mob
                })
                .count();
            if others > 0 {
                left_out.push(format!("a spawner's {others} other mobs"));
            }
            handled.extend(["SpawnData", "SpawnPotentials"]);
        }
        "Beacon" => {
            for (java_key, bedrock_key) in [("primary_effect", "primary"), ("secondary_effect", "secondary")]
            {
                if let Some(effect) = j.get_str(java_key).map(short) {
                    match BEACON_EFFECTS.iter().find(|(e, _)| *e == effect) {
                        Some((_, n)) => b.insert(bedrock_key, Tag::Int(*n)),
                        None => {
                            left_out.push(format!("beacon effect {effect}"));
                            None
                        }
                    };
                }
            }
            handled.extend(["primary_effect", "secondary_effect", "Levels"]);
        }
        "CommandBlock" => {
            let command = j.get_str("Command").unwrap_or_default();
            if !command.is_empty() {
                left_out.push("a command block's command, kept as written for Java".to_owned());
            }
            b.insert("Command", Tag::String(command.into()));
            for key in ["auto", "powered", "conditionMet", "TrackOutput"] {
                if let Some(n) = j.get_i64(key) {
                    b.insert(key, Tag::Byte(i8::from(n != 0)));
                }
            }
            if let Some(n) = j.get_i64("SuccessCount") {
                b.insert("SuccessCount", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
            handled.extend([
                "Command",
                "auto",
                "powered",
                "conditionMet",
                "TrackOutput",
                "SuccessCount",
                "LastOutput",
                "UpdateLastExecution",
                "LastExecution",
            ]);
        }
        "Skull" => {
            if j.get("profile").is_some() {
                left_out.push("a player head's player".to_owned());
            }
            handled.extend(["profile", "note_block_sound"]);
        }
        _ => {}
    }
    // What else it holds, where it says more than a placed one's.
    let placed = parsed(kind.java_default);
    for (k, v) in j.iter() {
        let k = k.to_string_lossy();
        if !handled.contains(&k.as_ref()) && placed.get(&k) != Some(v) && !says_nothing(v) {
            left_out.push(format!("{java_id} {k}"));
        }
    }
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        b.insert(k, Tag::Int(v));
    }
    Some(b)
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

// ----- Bedrock to Java

/// The Java block entity for the Bedrock record `b` of the block `java` (as
/// Java's state) at `at`; `None` where Java keeps none for the block.
pub fn java_block_entity(
    java: &BlockState,
    b: &Compound,
    at: [i32; 3],
    left_out: &mut Vec<String>,
) -> Option<Compound> {
    let kind = table::block_entity_of_java(&java.name)?;
    let id = b.get_str("id").unwrap_or_default();
    let mut j = parsed(kind.java_default);
    j.remove("components");
    let mut handled: Vec<&str> = vec!["id", "x", "y", "z", "BlockEntityVersion", "isMovable", "Findable"];
    if let Some(name) = b.get_str("CustomName").filter(|n| !n.is_empty()) {
        j.insert("CustomName", Tag::String(name.into()));
    }
    handled.push("CustomName");
    if let Some(loot) = b.get_str("LootTable").and_then(java_loot_table) {
        j.insert("LootTable", Tag::String(loot.as_str().into()));
        if let Some(seed) = b.get_i64("LootTableSeed") {
            j.insert("LootTableSeed", Tag::Long(seed));
        }
    }
    handled.extend(["LootTable", "LootTableSeed"]);
    match id {
        "Chest" | "Barrel" | "ShulkerBox" | "Hopper" | "Dispenser" | "Dropper" => {
            j.insert("Items", java_items(b, |s| s, left_out));
            handled.extend(["Items", "TransferCooldown", "pairlead", "pairx", "pairz", "facing"]);
        }
        "Crafter" => {
            j.insert("Items", java_items(b, |s| s, left_out));
            let bits = b.get_i64("disabled_slots").unwrap_or(0);
            j.insert("disabled_slots", Tag::IntArray((0..9).filter(|n| bits & (1 << n) != 0).collect()));
            handled.extend(["Items", "disabled_slots"]);
        }
        "Furnace" | "BlastFurnace" | "Smoker" => {
            j.insert("Items", java_items(b, |s| s, left_out));
            for (java_key, bedrock_key) in [
                ("cooking_time_spent", "CookTime"),
                ("lit_time_remaining", "BurnTime"),
                ("lit_total_time", "BurnDuration"),
            ] {
                if let Some(n) = b.get_i64(bedrock_key) {
                    j.insert(java_key, Tag::Int(i32::try_from(n).unwrap_or(0)));
                }
            }
            handled.extend(["Items", "CookTime", "BurnTime", "BurnDuration", "StoredXPInt"]);
        }
        "BrewingStand" => {
            j.insert(
                "Items",
                java_items(b, |s| BREWING.iter().find(|(_, bs)| *bs == s).map_or(s, |(js, _)| *js), left_out),
            );
            if let Some(n) = b.get_i64("CookTime") {
                j.insert("BrewTime", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
            if let Some(n) = b.get_i64("FuelAmount") {
                j.insert("Fuel", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
            handled.extend(["Items", "CookTime", "FuelAmount", "FuelTotal"]);
        }
        "Sign" | "HangingSign" => {
            for (java_key, bedrock_key) in [("front_text", "FrontText"), ("back_text", "BackText")] {
                if let Some(side) = b.get_compound(bedrock_key) {
                    j.insert(java_key, Tag::Compound(java_sign_side(side, left_out)));
                }
            }
            j.insert("is_waxed", Tag::Byte(i8::from(b.get_i64("IsWaxed") == Some(1))));
            handled.extend(["FrontText", "BackText", "IsWaxed"]);
        }
        "Banner" => {
            let patterns = crate::item_data::java_patterns(b, left_out);
            if !patterns.is_empty() {
                j.insert(
                    "patterns",
                    list(patterns.into_iter().map(Tag::Compound).collect(), TagKind::Compound),
                );
            }
            handled.extend(["Patterns", "Base", "Type"]);
        }
        "Lectern" => {
            if b.get_i64("hasBook") == Some(1)
                && let Some(book) = b.get_compound("book").and_then(|s| java_stack(s, left_out))
            {
                j.insert("Book", Tag::Compound(book));
                j.insert("Page", Tag::Int(int(b, "page").unwrap_or(0)));
            }
            handled.extend(["book", "hasBook", "page", "totalPages"]);
        }
        "Jukebox" => {
            if let Some(record) = b.get_compound("RecordItem").and_then(|s| java_stack(s, left_out)) {
                j.insert("RecordItem", Tag::Compound(record));
            }
            handled.extend(["RecordItem", "FinishedRecording", "TicksPlaying"]);
        }
        "EndGateway" => {
            j.insert("Age", Tag::Long(b.get_i64("Age").unwrap_or(0)));
            let exit: Vec<i32> = b
                .get_list("ExitPortal")
                .into_iter()
                .flat_map(List::iter)
                .filter_map(Tag::as_i64)
                .filter_map(|v| i32::try_from(v).ok())
                .collect();
            // Three zeros: it leads nowhere yet.
            if exit.len() == 3 && exit != [0, 0, 0] {
                j.insert("exit_portal", Tag::IntArray(exit));
            }
            handled.extend(["Age", "ExitPortal", "EndGatewayBadPosChecked"]);
        }
        "Campfire" => {
            // Bedrock keeps no total cooking time; Java cooks an item whose
            // total is 0 at once, so each held item gets the campfire
            // recipes' time (600 ticks in every vanilla one).
            let mut items = Vec::new();
            let mut times = Vec::with_capacity(4);
            let mut totals = Vec::with_capacity(4);
            for slot in 0..4i8 {
                let mut total = 0;
                if let Some(mut stack) =
                    b.get_compound(&format!("Item{}", slot + 1)).and_then(|s| java_stack(s, left_out))
                {
                    stack.insert("Slot", Tag::Byte(slot));
                    items.push(Tag::Compound(stack));
                    total = CAMPFIRE_COOKING_TIME;
                }
                times.push(int(b, &format!("ItemTime{}", slot + 1)).unwrap_or(0));
                totals.push(total);
            }
            j.insert("Items", list(items, TagKind::Compound));
            j.insert("CookingTimes", Tag::IntArray(times));
            j.insert("CookingTotalTimes", Tag::IntArray(totals));
            handled.extend([
                "Item1",
                "Item2",
                "Item3",
                "Item4",
                "ItemTime1",
                "ItemTime2",
                "ItemTime3",
                "ItemTime4",
            ]);
        }
        "DecoratedPot" => {
            if let Some(item) = b.get_compound("item").and_then(|s| java_stack(s, left_out)) {
                j.insert("item", Tag::Compound(item));
            }
            if b.get_list("sherds").is_some_and(|l| !l.is_empty()) {
                left_out.push("a decorated pot's sherds".to_owned());
            }
            handled.extend(["item", "sherds", "animation"]);
        }
        "MobSpawner" => {
            if let Some(mob) = b.get_str("EntityIdentifier").filter(|m| !m.is_empty()) {
                match table::entity_of_bedrock(mob, None).and_then(|t| t.java) {
                    Some(java_mob) => {
                        let mut entity = Compound::new();
                        entity.insert("id", Tag::String(java_mob.into()));
                        let mut data = Compound::new();
                        data.insert("entity", Tag::Compound(entity));
                        j.insert("SpawnData", Tag::Compound(data));
                    }
                    None => left_out.push(format!("spawner of {mob}, which Java has not")),
                }
            }
            for key in [
                "Delay",
                "MinSpawnDelay",
                "MaxSpawnDelay",
                "SpawnCount",
                "MaxNearbyEntities",
                "RequiredPlayerRange",
                "SpawnRange",
            ] {
                if let Some(n) = b.get_i64(key) {
                    j.insert(key, short_tag(n));
                }
                handled.push(key);
            }
            handled.extend([
                "EntityIdentifier",
                "DisplayEntityHeight",
                "DisplayEntityScale",
                "DisplayEntityWidth",
            ]);
        }
        "Beacon" => {
            for (java_key, bedrock_key) in [("primary_effect", "primary"), ("secondary_effect", "secondary")]
            {
                let n = b.get_i64(bedrock_key).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                match BEACON_EFFECTS.iter().find(|(_, e)| i64::from(*e) == n) {
                    Some((name, _)) => {
                        j.insert(java_key, Tag::String(format!("minecraft:{name}").as_str().into()));
                    }
                    None => left_out.push(format!("beacon effect number {n}")),
                }
            }
            handled.extend(["primary", "secondary"]);
        }
        "CommandBlock" => {
            let command = b.get_str("Command").unwrap_or_default();
            if !command.is_empty() {
                left_out.push("a command block's command, kept as written for Bedrock".to_owned());
            }
            j.insert("Command", Tag::String(command.into()));
            for key in ["auto", "powered", "conditionMet", "TrackOutput"] {
                if let Some(n) = b.get_i64(key) {
                    j.insert(key, Tag::Byte(i8::from(n != 0)));
                }
            }
            if let Some(n) = b.get_i64("SuccessCount") {
                j.insert("SuccessCount", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
            handled.extend([
                "Command",
                "auto",
                "powered",
                "conditionMet",
                "TrackOutput",
                "SuccessCount",
                "ExecuteOnFirstTick",
                "LPCommandMode",
                "LPCondionalMode",
                "LPRedstoneMode",
                "LastExecution",
                "LastOutput",
                "LastOutputIsRawMessage",
                "LastOutputParams",
                "TickDelay",
                "Version",
            ]);
        }
        "Skull" => handled.extend(["SkullType", "Rotation", "DoingAnimation", "MouthTickCount"]),
        "Bed" => handled.push("color"),
        "PistonArm" | "Music" | "FlowerPot" | "CopperGolemStatue" => return None,
        _ => {}
    }
    // What else it holds, where it says more than a placed one's.
    let placed = kind.bedrock.map(parsed).unwrap_or_default();
    for (k, v) in b.iter() {
        let k = k.to_string_lossy();
        if !handled.contains(&k.as_ref()) && placed.get(&k) != Some(v) && !says_nothing(v) {
            left_out.push(format!("{} {k}", kind.java_id));
        }
    }
    j.insert("id", Tag::String(kind.java_id.into()));
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        j.insert(k, Tag::Int(v));
    }
    Some(j)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(s: &str) -> Compound {
        parsed(s)
    }

    fn show(c: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(&Tag::Compound(c.clone()))
    }

    /// A Java block entity to Bedrock and back, with what each named.
    fn there_and_back(block: &str, java: &str) -> (Compound, Compound) {
        let state: BlockState = block.parse().unwrap();
        let mut lost = Vec::new();
        let b = bedrock_block_entity(&state, &snbt(java), [1, 64, 2], &mut lost).unwrap();
        assert!(lost.is_empty(), "{block}: {lost:?}");
        let j = java_block_entity(&state, &b, [1, 64, 2], &mut lost).unwrap();
        assert!(lost.is_empty(), "{block} back: {lost:?}");
        (b, j)
    }

    #[test]
    fn a_chest_keeps_its_name_items_and_a_shulker_box_in_it_with_its_own() {
        let (b, j) = there_and_back(
            "minecraft:chest[facing=north,type=single,waterlogged=false]",
            r#"{id: "minecraft:chest", x: 1, y: 64, z: 2, CustomName: "Loot", Items: [{Slot: 0b, id: "minecraft:diamond", count: 5}, {Slot: 26b, id: "minecraft:red_shulker_box", count: 1, components: {"minecraft:container": [{slot: 3, item: {id: "minecraft:apple", count: 2}}]}}]}"#,
        );
        assert_eq!(b.get_str("id"), Some("Chest"));
        let s = show(&b);
        assert!(
            s.contains(r#"CustomName: "Loot""#) && s.contains(r#"Name: "minecraft:diamond", Slot: 0b"#),
            "{s}"
        );
        assert!(
            s.contains(r#"tag: {Items: [{Count: 2b, Damage: 0s, Name: "minecraft:apple", Slot: 3b"#),
            "{s}"
        );
        let s = show(&j);
        assert!(s.contains(r#"{id: "minecraft:diamond", count: 5, Slot: 0b}"#), "{s}");
        assert!(
            s.contains(r#""minecraft:container": [{slot: 3, item: {id: "minecraft:apple", count: 2}}]"#),
            "{s}"
        );
        assert_eq!(j.get_str("id"), Some("minecraft:chest"));
    }

    #[test]
    fn a_sign_keeps_its_lines_colour_glow_and_wax() {
        let (b, j) = there_and_back(
            "minecraft:oak_sign[rotation=0,waterlogged=false]",
            r#"{id: "minecraft:sign", is_waxed: 1b, front_text: {has_glowing_text: 1b, color: "blue", messages: [{text: "One"}, {text: "Two"}, {text: ""}, {text: ""}]}, back_text: {has_glowing_text: 0b, color: "black", messages: ["", "", "", "Four"]}}"#,
        );
        let front = b.get_compound("FrontText").unwrap();
        assert_eq!(
            (front.get_str("Text"), front.get_i64("SignTextColor"), front.get_i64("IgnoreLighting")),
            (Some("One\nTwo"), Some(-12_827_478), Some(1))
        );
        assert_eq!(b.get_compound("BackText").unwrap().get_str("Text"), Some("\n\n\nFour"));
        assert_eq!(b.get_i64("IsWaxed"), Some(1));
        let s = show(&j);
        assert!(
            s.contains(
                r#"front_text: {has_glowing_text: 1b, color: "blue", messages: ["One", "Two", "", ""]}"#
            ),
            "{s}"
        );
        assert!(s.contains(r#"messages: ["", "", "", "Four"]"#) && s.contains("is_waxed: 1b"), "{s}");
    }

    #[test]
    fn a_brewing_stand_s_slots_are_each_game_s() {
        let (b, j) = there_and_back(
            "minecraft:brewing_stand[has_bottle_0=true,has_bottle_1=false,has_bottle_2=false]",
            r#"{id: "minecraft:brewing_stand", Items: [{Slot: 0b, id: "minecraft:potion", count: 1}, {Slot: 3b, id: "minecraft:nether_wart", count: 4}, {Slot: 4b, id: "minecraft:blaze_powder", count: 2}], Fuel: 7, BrewTime: 100}"#,
        );
        let s = show(&b);
        assert!(
            s.contains(r#"Name: "minecraft:nether_wart", Slot: 0b"#)
                && s.contains(r#"Name: "minecraft:potion", Slot: 1b"#)
                && s.contains(r#"Name: "minecraft:blaze_powder", Slot: 4b"#),
            "{s}"
        );
        let s = show(&j);
        assert!(
            s.contains(r#"{potion: "minecraft:water"}}, Slot: 0b"#)
                && s.contains(r#"id: "minecraft:nether_wart", count: 4, Slot: 3b"#),
            "{s}"
        );
        assert_eq!((j.get_i64("Fuel"), j.get_i64("BrewTime")), (Some(7), Some(100)));
    }

    #[test]
    fn banners_lecterns_campfires_spawners_beacons_and_crafters() {
        let (b, j) = there_and_back(
            "minecraft:red_banner[rotation=4]",
            r#"{id: "minecraft:banner", patterns: [{color: "white", pattern: "minecraft:stripe_top"}, {color: "black", pattern: "minecraft:creeper"}]}"#,
        );
        assert_eq!(
            show(b.get_compound("Patterns").map_or(&Compound::new(), |c| c)),
            "{}",
            "a list, not a compound"
        );
        assert!(
            cubit_nbt::snbt::to_snbt(b.get("Patterns").unwrap())
                .contains(r#"{Color: 15, Pattern: "ts"}, {Color: 0, Pattern: "cre"}"#)
        );
        assert!(show(&j).contains(r#"patterns: [{color: "white", pattern: "minecraft:stripe_top"}, {color: "black", pattern: "minecraft:creeper"}]"#), "{}", show(&j));

        let (b, j) = there_and_back(
            "minecraft:lectern[facing=north,has_book=true,powered=false]",
            r#"{id: "minecraft:lectern", Page: 1, Book: {id: "minecraft:writable_book", count: 1, components: {"minecraft:writable_book_content": {pages: [{raw: "First"}, {raw: "Second"}]}}}}"#,
        );
        let s = show(&b);
        assert!(s.contains("hasBook: 1b") && s.contains("page: 1") && s.contains("totalPages: 2"), "{s}");
        assert!(
            s.contains(r#"pages: [{photoname: "", text: "First"}, {photoname: "", text: "Second"}]"#),
            "{s}"
        );
        let s = show(&j);
        assert!(
            s.contains(r#""minecraft:writable_book_content": {pages: [{raw: "First"}, {raw: "Second"}]}"#)
                && s.contains("Page: 1"),
            "{s}"
        );

        let (b, j) = there_and_back(
            "minecraft:campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]",
            r#"{id: "minecraft:campfire", Items: [{Slot: 2b, id: "minecraft:beef", count: 1}], CookingTimes: [I; 0, 0, 120, 0], CookingTotalTimes: [I; 0, 0, 600, 0]}"#,
        );
        assert!(
            show(&b).contains(r#"Item3: {Count: 1b, Damage: 0s, Name: "minecraft:beef""#)
                && b.get_i64("ItemTime3") == Some(120),
            "{}",
            show(&b)
        );
        assert!(show(&j).contains(r#"Items: [{id: "minecraft:beef", count: 1, Slot: 2b}]"#), "{}", show(&j));
        // Java cooks an item whose total time is 0 on the next tick: the held one gets the recipes' 600.
        assert!(
            show(&j).contains("CookingTimes: [I; 0, 0, 120, 0], CookingTotalTimes: [I; 0, 0, 600, 0]"),
            "{}",
            show(&j)
        );

        let (b, j) = there_and_back(
            "minecraft:spawner",
            r#"{id: "minecraft:mob_spawner", SpawnData: {entity: {id: "minecraft:zombified_piglin"}}, Delay: 5s}"#,
        );
        assert_eq!(
            (b.get_str("EntityIdentifier"), b.get_i64("Delay")),
            (Some("minecraft:zombie_pigman"), Some(5))
        );
        assert!(
            show(&j).contains(r#"SpawnData: {entity: {id: "minecraft:zombified_piglin"}}"#),
            "{}",
            show(&j)
        );

        let (b, j) = there_and_back(
            "minecraft:beacon",
            r#"{id: "minecraft:beacon", primary_effect: "minecraft:haste", secondary_effect: "minecraft:regeneration"}"#,
        );
        assert_eq!((b.get_i64("primary"), b.get_i64("secondary")), (Some(3), Some(10)));
        assert_eq!(
            (j.get_str("primary_effect"), j.get_str("secondary_effect")),
            (Some("minecraft:haste"), Some("minecraft:regeneration"))
        );

        let (b, j) = there_and_back(
            "minecraft:crafter[crafting=false,orientation=north_up,triggered=false]",
            r#"{id: "minecraft:crafter", disabled_slots: [I; 0, 4, 8]}"#,
        );
        assert_eq!(b.get_i64("disabled_slots"), Some(0b1_0001_0001));
        assert!(matches!(j.get("disabled_slots"), Some(Tag::IntArray(a)) if *a == vec![0, 4, 8]));
    }

    #[test]
    fn what_cannot_go_is_named() {
        let mut lost = Vec::new();
        let state: BlockState = "minecraft:beehive[facing=north,honey_level=0]".parse().unwrap();
        let b = bedrock_block_entity(
            &state,
            &snbt(r#"{id: "minecraft:beehive", bees: [{entity_data: {id: "minecraft:bee"}}]}"#),
            [0, 0, 0],
            &mut lost,
        );
        assert!(b.is_some());
        assert_eq!(lost, ["minecraft:beehive bees"]);
    }

    #[test]
    fn a_gateway_keeps_where_it_leads() {
        let mut lost = Vec::new();
        let gateway: BlockState = "minecraft:end_gateway".parse().unwrap();
        let j = snbt(r#"{id: "minecraft:end_gateway", Age: 5000L, exit_portal: [I; 1000, 75, -12]}"#);
        let b = bedrock_block_entity(&gateway, &j, [96, 75, 0], &mut lost).unwrap();
        let exit: Vec<i64> = b.get_list("ExitPortal").unwrap().iter().filter_map(Tag::as_i64).collect();
        assert_eq!((b.get_i64("Age"), exit), (Some(5000), vec![1000, 75, -12]));
        let back = java_block_entity(&gateway, &b, [96, 75, 0], &mut lost).unwrap();
        assert_eq!(back.get("exit_portal"), j.get("exit_portal"));
        assert_eq!((back.get_i64("Age"), lost.len()), (Some(5000), 0), "{lost:?}");
    }
}
