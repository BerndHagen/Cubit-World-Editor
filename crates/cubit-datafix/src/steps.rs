//! The steps, each at the first release that stores data its way. A world
//! or file between releases (a snapshot) is treated as the release before.

use cubit_nbt::{Compound, Tag};

use crate::{Report, Span, list, string, text};

/// First data versions of releases that changed how data is stored.
pub const V1_14: i32 = 1952;
pub const V1_16: i32 = 2566;
pub const V1_20: i32 = 3463;
pub const V1_20_5: i32 = 3837;
pub const V1_21: i32 = 3953;
pub const V1_21_2: i32 = 4080;
pub const V1_21_4: i32 = 4189;
pub const V1_21_5: i32 = 4325;
/// The 26.3 snapshot whose DataFixer (`SignsOpFlagFix`) marks every sign it
/// upgrades as allowed to use operator features.
pub const V26_3_SIGN_OPS: i32 = 5002;
/// The first version that stores default block states by name alone (`cubit_chunk::ID_PALETTE`).
pub const V26_3: i32 = 5009;

/// Items renamed by a release, other than blocks (whose renames the block
/// registry knows): old id, new id, the release's data version.
const ITEM_RENAMES: [(&str, &str, i32); 6] = [
    ("minecraft:cactus_green", "minecraft:green_dye", V1_14),
    ("minecraft:rose_red", "minecraft:red_dye", V1_14),
    ("minecraft:dandelion_yellow", "minecraft:yellow_dye", V1_14),
    ("minecraft:zombie_pigman_spawn_egg", "minecraft:zombified_piglin_spawn_egg", V1_16),
    ("minecraft:scute", "minecraft:turtle_scute", V1_20_5),
    ("minecraft:sweeping", "minecraft:sweeping_edge", V1_20_5),
];

/// Every rename with its release, oldest first: the item renames above and
/// each block rename at the first block table that no longer has the old name.
fn renames() -> Vec<(&'static str, &'static str, i32)> {
    let mut all: Vec<(&str, &str, i32)> =
        ITEM_RENAMES.iter().filter(|r| !r.0.contains("sweeping")).copied().collect();
    let tables: Vec<i32> = cubit_registry::table_versions().collect();
    for (old, new) in cubit_registry::RENAMES {
        if let Some(&at) = tables.iter().find(|&&v| !cubit_registry::knows(v, old)) {
            all.push((old, new, at));
        }
    }
    all.sort_by_key(|r| r.2);
    all
}

fn rename(id: &str, span: Span) -> Option<String> {
    let mut id = id.to_owned();
    let mut changed = false;
    let all = renames();
    if span.from < span.to {
        for (old, new, at) in &all {
            if span.up(*at) && id == *old {
                id = (*new).to_owned();
                changed = true;
            }
        }
    } else {
        for (old, new, at) in all.iter().rev() {
            if span.down(*at) && id == *new {
                id = (*old).to_owned();
                changed = true;
            }
        }
    }
    changed.then_some(id)
}

/// An enchantment's id in the target version.
fn enchantment_id(id: &str, span: Span) -> String {
    let (old, new, at) = ITEM_RENAMES[5];
    if span.up(at) && id == old {
        new.to_owned()
    } else if span.down(at) && id == new {
        old.to_owned()
    } else {
        id.to_owned()
    }
}

// ----- running the steps ----------------------------------------------------

/// A step: the release it came with, how to go up past it, how to go down.
type Step = (i32, fn(&mut Compound, &mut Report), fn(&mut Compound, &mut Report));

fn run(data: &mut Compound, span: Span, report: &mut Report, steps: &[Step]) {
    if span.from < span.to {
        for (at, up, _) in steps {
            if span.up(*at) {
                up(data, report);
            }
        }
    } else {
        for (at, _, down) in steps.iter().rev() {
            if span.down(*at) {
                down(data, report);
            }
        }
    }
}

// ----- block entities ------------------------------------------------------

pub(crate) fn block_entity(data: &mut Compound, span: Span, report: &mut Report) {
    run(
        data,
        span,
        report,
        &[
            (V1_20, sign_up, sign_down),
            (V1_20, drop_listener, drop_listener),
            (V1_20_5, banner_up, banner_down),
            (V1_21_4, furnace_up, furnace_down),
            (V1_21_5, block_entity_text_up, block_entity_text_down),
            (V26_3_SIGN_OPS, sign_ops_up, sign_ops_down),
            (V26_3, keep, state_names_down),
        ],
    );
}

/// The game sets `allow_op_features` on every sign and hanging sign written
/// before it, so their click commands keep working as they did.
fn sign_ops_up(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        data.insert("allow_op_features", Tag::Byte(1));
    }
}

/// Older versions have no such flag; their signs behave as with it.
fn sign_ops_down(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        data.remove("allow_op_features");
    }
}

fn is_sign(data: &Compound) -> bool {
    matches!(data.get_str("id"), Some("minecraft:sign" | "minecraft:hanging_sign"))
}

fn sign_up(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        sign_sides(data);
    }
}

fn sign_down(data: &mut Compound, report: &mut Report) {
    if is_sign(data) {
        sign_lines(data, report);
    }
}

fn banner_up(data: &mut Compound, _: &mut Report) {
    if data.get_str("id") == Some("minecraft:banner")
        && let Some(Tag::List(p)) = data.remove("Patterns")
    {
        data.insert("patterns", list(p.iter().filter_map(Tag::as_compound).map(pattern_up).collect()));
    }
}

fn banner_down(data: &mut Compound, report: &mut Report) {
    if data.get_str("id") == Some("minecraft:banner")
        && let Some(Tag::List(p)) = data.remove("patterns")
    {
        data.insert(
            "Patterns",
            list(p.iter().filter_map(Tag::as_compound).filter_map(|c| pattern_down(c, report)).collect()),
        );
    }
}

/// Furnaces, smokers and blast furnaces, whose fields 1.21.4 renamed.
const FURNACE_FIELDS: [(&str, &str); 3] = [
    ("BurnTime", "lit_time_remaining"),
    ("CookTime", "cooking_time_spent"),
    ("CookTimeTotal", "cooking_total_time"),
];

fn is_furnace(data: &Compound) -> bool {
    matches!(data.get_str("id"), Some("minecraft:furnace" | "minecraft:smoker" | "minecraft:blast_furnace"))
}

fn furnace_up(data: &mut Compound, _: &mut Report) {
    if !is_furnace(data) {
        return;
    }
    for (old, new) in FURNACE_FIELDS {
        if let Some(v) = data.remove(old) {
            data.insert(new, v);
        }
    }
    // The fuel's full burn time was not stored before; the game takes what is left.
    if !data.contains_key("lit_total_time") {
        let left = data.get("lit_time_remaining").cloned().unwrap_or(Tag::Short(0));
        data.insert("lit_total_time", left);
    }
}

fn furnace_down(data: &mut Compound, _: &mut Report) {
    if !is_furnace(data) {
        return;
    }
    for (old, new) in FURNACE_FIELDS {
        if let Some(v) = data.remove(new) {
            data.insert(old, v);
        }
    }
    data.remove("lit_total_time");
}

/// 1.21.5: names and sign text as NBT text components.
fn block_entity_text_up(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_nbt);
    for side in ["front_text", "back_text"] {
        if let Some(Tag::Compound(s)) = data.get_mut(side) {
            for key in ["messages", "filtered_messages"] {
                map_text_list(s, key, text::to_nbt);
            }
        }
    }
}

fn block_entity_text_down(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_json);
    for side in ["front_text", "back_text"] {
        if let Some(Tag::Compound(s)) = data.get_mut(side) {
            for key in ["messages", "filtered_messages"] {
                map_text_list(s, key, text::to_json);
            }
        }
    }
}

fn map_text(c: &mut Compound, key: &str, f: fn(&Tag) -> Tag) {
    if let Some(v) = c.get(key) {
        let v = f(v);
        c.insert(key, v);
    }
}

fn map_text_list(c: &mut Compound, key: &str, f: fn(&Tag) -> Tag) {
    if let Some(Tag::List(l)) = c.get(key) {
        let items: Vec<Tag> = l.iter().map(f).collect();
        c.insert(key, text::list_of(items));
    }
}

// ----- entities -------------------------------------------------------------

pub(crate) fn entity(data: &mut Compound, span: Span, report: &mut Report) {
    run(
        data,
        span,
        report,
        &[
            (V1_16, entity_1_16_up, entity_1_16_down),
            (V1_20, drop_listener, drop_listener),
            (V1_20_5, jump_strength_up, jump_strength_down),
            (V1_21, attributes_up, attributes_down),
            (V1_21_2, attribute_prefix_up, attribute_prefix_down),
            (V1_21_2, boat_up, boat_down),
            (V1_21_5, entity_1_21_5_up, entity_1_21_5_down),
            (V1_21_5, potion_up, potion_down),
            (V26_3, keep, state_names_down),
        ],
    );
}

fn map_attribute_names(data: &mut Compound, list_key: &str, name_key: &str, f: fn(&str) -> String) {
    if let Some(Tag::List(attrs)) = data.get(list_key).cloned() {
        let renamed = attrs
            .iter()
            .map(|a| match a {
                Tag::Compound(c) => {
                    let mut c = c.clone();
                    if let Some(name) = c.get_str(name_key).map(str::to_owned) {
                        c.insert(name_key, string(f(&name)));
                    }
                    Tag::Compound(c)
                }
                other => other.clone(),
            })
            .collect();
        data.insert(list_key, list(renamed));
    }
}

/// 1.16 named attributes in snake case under the `minecraft` namespace.
fn attribute_names_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        if name.contains(':') {
            return name.to_owned();
        }
        let snake: String = name
            .chars()
            .flat_map(|c| if c.is_ascii_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] })
            .collect();
        format!("minecraft:{snake}")
    });
}

fn attribute_names_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        let Some(rest) = name.strip_prefix("minecraft:") else { return name.to_owned() };
        let mut out = String::new();
        let mut upper = false;
        for c in rest.chars() {
            if c == '_' {
                upper = true;
            } else if upper {
                out.push(c.to_ascii_uppercase());
                upper = false;
            } else {
                out.push(c);
            }
        }
        out
    });
}

/// 1.16: attribute names, the zombified piglin's name, and each memory of a
/// mob (a villager's bed and workplace) under `value`.
fn entity_1_16_up(data: &mut Compound, report: &mut Report) {
    attribute_names_up(data, report);
    if data.get_str("id") == Some("minecraft:zombie_pigman") {
        data.insert("id", string("minecraft:zombified_piglin"));
    }
    map_memories(data, |_, memory| {
        let mut c = Compound::new();
        c.insert("value", memory.clone());
        Some(Tag::Compound(c))
    });
}

fn entity_1_16_down(data: &mut Compound, report: &mut Report) {
    attribute_names_down(data, report);
    if data.get_str("id") == Some("minecraft:zombified_piglin") {
        data.insert("id", string("minecraft:zombie_pigman"));
    }
    // A memory the game does not know stops it from loading the mob.
    const KNOWN: [&str; 6] =
        ["home", "job_site", "meeting_point", "last_slept", "last_woken", "last_worked_at_poi"];
    map_memories(data, |name, memory| {
        let known = name.strip_prefix("minecraft:").is_some_and(|n| KNOWN.contains(&n));
        memory.as_compound().filter(|_| known).and_then(|c| c.get("value")).cloned()
    });
    // Before 1.16 the game warns of an attack damage on a mob that does not attack;
    // one that does has its usual one without.
    if let Some(Tag::List(attrs)) = data.get("Attributes").cloned() {
        let damage =
            |a: &Tag| a.as_compound().and_then(|c| c.get_str("Name")) == Some("generic.attackDamage");
        data.insert("Attributes", list(attrs.iter().filter(|a| !damage(a)).cloned().collect()));
    }
}

fn map_memories(data: &mut Compound, f: impl Fn(&str, &Tag) -> Option<Tag>) {
    let Some(Tag::Compound(brain)) = data.get_mut("Brain") else { return };
    let Some(Tag::Compound(memories)) = brain.get_mut("memories") else { return };
    let mut out = Compound::new();
    for (k, v) in memories.iter() {
        if let Some(v) = f(&k.to_string_lossy(), v) {
            out.insert(k.clone(), v);
        }
    }
    *memories = out;
}

/// 1.20 stores what a sculk block, a warden or an allay is listening to in
/// another form; it lasts a moment, and the game starts it anew.
fn drop_listener(data: &mut Compound, _: &mut Report) {
    data.remove("listener");
}

/// Nothing to change: the version reads the older form.
fn keep(_: &mut Compound, _: &mut Report) {}

/// Since 26.3 a block in its default state is stored by its name alone,
/// also where an entity carries one; before, each is a compound.
fn state_names_down(data: &mut Compound, _: &mut Report) {
    for key in
        ["BlockState", "carriedBlockState", "block_state", "DisplayState", "inBlockState", "blockState"]
    {
        if let Some(name) = data.get_str(key).map(str::to_owned) {
            let mut c = Compound::new();
            c.insert("Name", string(name));
            data.insert(key, Tag::Compound(c));
        }
    }
}

/// Boats before 1.21.2 are one kind, their wood a `Type`.
fn boat_up(data: &mut Compound, _: &mut Report) {
    let chest = match data.get_str("id") {
        Some("minecraft:boat") => "",
        Some("minecraft:chest_boat") => "chest_",
        _ => return,
    };
    let wood = data.get_str("Type").unwrap_or("oak").to_owned();
    data.remove("Type");
    let hull = if wood == "bamboo" { "raft" } else { "boat" };
    data.insert("id", string(format!("minecraft:{wood}_{chest}{hull}")));
}

fn boat_down(data: &mut Compound, _: &mut Report) {
    let Some(id) = data.get_str("id").and_then(|i| i.strip_prefix("minecraft:")) else { return };
    let Some(rest) = id.strip_suffix("_boat").or_else(|| id.strip_suffix("_raft")) else { return };
    let (wood, kind) = match rest.strip_suffix("_chest") {
        Some(wood) => (wood, "minecraft:chest_boat"),
        None => (rest, "minecraft:boat"),
    };
    // Woods newer than the split sail on as birch.
    let wood = if matches!(wood, "pale_oak" | "poplar") { "birch" } else { wood }.to_owned();
    data.insert("Type", string(wood));
    data.insert("id", string(kind));
}

/// 1.21.5 made a thrown potion two kinds, splash and lingering.
fn potion_up(data: &mut Compound, _: &mut Report) {
    if data.get_str("id") == Some("minecraft:potion") {
        let lingers =
            data.get_compound("Item").and_then(|i| i.get_str("id")) == Some("minecraft:lingering_potion");
        data.insert(
            "id",
            string(if lingers { "minecraft:lingering_potion" } else { "minecraft:splash_potion" }),
        );
    }
}

fn potion_down(data: &mut Compound, _: &mut Report) {
    if matches!(data.get_str("id"), Some("minecraft:splash_potion" | "minecraft:lingering_potion")) {
        data.insert("id", string("minecraft:potion"));
    }
}

/// 1.20.5 gave every living entity a jump strength, which only horses had.
fn jump_strength_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        name.replace("minecraft:horse.jump_strength", "minecraft:generic.jump_strength")
    });
}

fn jump_strength_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        name.replace("minecraft:generic.jump_strength", "minecraft:horse.jump_strength")
    });
}

/// 1.21: `Attributes [{Name, Base}]` became `attributes [{id, base}]`.
fn attributes_up(data: &mut Compound, report: &mut Report) {
    let Some(Tag::List(attrs)) = data.remove("Attributes") else { return };
    let converted = attrs
        .iter()
        .filter_map(Tag::as_compound)
        .map(|a| {
            let mut c = Compound::new();
            if let Some(n) = a.get("Name") {
                c.insert("id", n.clone());
            }
            if let Some(b) = a.get("Base") {
                c.insert("base", b.clone());
            }
            if a.get_list("Modifiers").is_some_and(|m| !m.is_empty()) {
                report.lose("attribute modifiers on entities");
            }
            Tag::Compound(c)
        })
        .collect();
    data.insert("attributes", list(converted));
}

fn attributes_down(data: &mut Compound, report: &mut Report) {
    let Some(Tag::List(attrs)) = data.remove("attributes") else { return };
    let converted = attrs
        .iter()
        .filter_map(Tag::as_compound)
        .map(|a| {
            let mut c = Compound::new();
            if let Some(n) = a.get("id") {
                c.insert("Name", n.clone());
            }
            if let Some(b) = a.get("base") {
                c.insert("Base", b.clone());
            }
            if a.get_list("modifiers").is_some_and(|m| !m.is_empty()) {
                report.lose("attribute modifiers on entities");
            }
            Tag::Compound(c)
        })
        .collect();
    data.insert("Attributes", list(converted));
}

/// 1.21.2 dropped the group from attribute names: `generic.max_health` is `max_health`.
fn attribute_prefix_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "attributes", "id", |id| {
        for group in ["generic.", "player.", "zombie.", "horse."] {
            if let Some(rest) = id.strip_prefix(&format!("minecraft:{group}")) {
                return format!("minecraft:{rest}");
            }
        }
        id.to_owned()
    });
}

fn attribute_prefix_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "attributes", "id", |id| {
        let Some(rest) = id.strip_prefix("minecraft:") else { return id.to_owned() };
        let group = match rest {
            "block_interaction_range"
            | "entity_interaction_range"
            | "block_break_speed"
            | "mining_efficiency"
            | "sneaking_speed"
            | "submerged_mining_speed"
            | "sweeping_damage_ratio" => "player.",
            "spawn_reinforcements" => "zombie.",
            _ if rest.contains('.') => "",
            _ => "generic.",
        };
        format!("minecraft:{group}{rest}")
    });
}

/// Equipment slots, as 1.21.5 names them, in the old lists' order.
const ARMOR: [&str; 4] = ["feet", "legs", "chest", "head"];
const HANDS: [&str; 2] = ["mainhand", "offhand"];
/// The drop chance the game leaves out, as 1.21.5 does.
const DEFAULT_DROP: f32 = 0.085;

/// 1.21.5: names as NBT text, equipment by slot, fall distance as a double,
/// a hanging entity's block as `block_pos`.
fn entity_1_21_5_up(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_nbt);
    let mut equipment = Compound::new();
    let mut chances = Compound::new();
    for (items_key, chances_key, slots) in
        [("ArmorItems", "ArmorDropChances", &ARMOR[..]), ("HandItems", "HandDropChances", &HANDS[..])]
    {
        let items = data.remove(items_key);
        let drops = data.remove(chances_key);
        if let Some(Tag::List(items)) = items {
            for (slot, item) in slots.iter().zip(items.iter()) {
                if let Some(c) = item.as_compound().filter(|c| !c.is_empty()) {
                    equipment.insert(*slot, Tag::Compound(c.clone()));
                }
            }
        }
        if let Some(Tag::List(drops)) = drops {
            for (slot, d) in slots.iter().zip(drops.iter()) {
                if let Tag::Float(f) = d
                    && (*f - DEFAULT_DROP).abs() > f32::EPSILON
                {
                    chances.insert(*slot, Tag::Float(*f));
                }
            }
        }
    }
    if let Some(body) =
        data.remove("body_armor_item").filter(|b| b.as_compound().is_some_and(|c| !c.is_empty()))
    {
        equipment.insert("body", body);
    }
    if let Some(Tag::Float(f)) = data.remove("body_armor_drop_chance")
        && (f - DEFAULT_DROP).abs() > f32::EPSILON
    {
        chances.insert("body", Tag::Float(f));
    }
    if !equipment.is_empty() {
        data.insert("equipment", Tag::Compound(equipment));
    }
    if !chances.is_empty() {
        data.insert("drop_chances", Tag::Compound(chances));
    }
    if let Some(f) = data.remove("FallDistance") {
        let d = match f {
            Tag::Float(f) => f64::from(f),
            Tag::Double(d) => d,
            _ => 0.0,
        };
        data.insert("fall_distance", Tag::Double(d));
    }
    let tile = ["TileX", "TileY", "TileZ"].map(|k| data.get_i64(k).and_then(|v| i32::try_from(v).ok()));
    if let [Some(x), Some(y), Some(z)] = tile {
        for k in ["TileX", "TileY", "TileZ"] {
            data.remove(k);
        }
        data.insert("block_pos", Tag::IntArray(vec![x, y, z]));
    }
}

fn entity_1_21_5_down(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_json);
    let equipment = data.remove("equipment").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    let chances = data.remove("drop_chances").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    let has_equipment = !equipment.is_empty();
    for (items_key, chances_key, slots) in
        [("ArmorItems", "ArmorDropChances", &ARMOR[..]), ("HandItems", "HandDropChances", &HANDS[..])]
    {
        if has_equipment {
            let items = slots
                .iter()
                .map(|s| equipment.get(s).cloned().unwrap_or_else(|| Tag::Compound(Compound::new())))
                .collect();
            data.insert(items_key, list(items));
        }
        if !chances.is_empty() {
            let drops =
                slots.iter().map(|s| chances.get(s).cloned().unwrap_or(Tag::Float(DEFAULT_DROP))).collect();
            data.insert(chances_key, list(drops));
        }
    }
    if let Some(body) = equipment.get("body") {
        data.insert("body_armor_item", body.clone());
    }
    if let Some(Tag::Double(d)) = data.remove("fall_distance") {
        // Fall distances are a few hundred blocks at most.
        #[allow(clippy::cast_possible_truncation)]
        let f = d as f32;
        data.insert("FallDistance", Tag::Float(f));
    }
    if let Some(Tag::IntArray(p)) = data.remove("block_pos")
        && p.len() == 3
    {
        data.insert("TileX", Tag::Int(p[0]));
        data.insert("TileY", Tag::Int(p[1]));
        data.insert("TileZ", Tag::Int(p[2]));
    }
}

// ----- items ----------------------------------------------------------------

pub(crate) fn item(item: &mut Compound, span: Span, report: &mut Report) {
    if span.from < span.to
        && let Some(id) = item.get_str("id").and_then(|id| rename(id, span))
    {
        item.insert("id", string(id));
    }
    run(
        item,
        span,
        report,
        &[
            (V1_20_5, componentize, decomponentize),
            (V1_21_4, model_data_up, model_data_down),
            (V1_21_5, item_1_21_5_up, item_1_21_5_down),
        ],
    );
    if span.from > span.to
        && let Some(id) = item.get_str("id").and_then(|id| rename(id, span))
    {
        item.insert("id", string(id));
    }
    rename_enchantments(item, span);
}

fn components_mut(item: &mut Compound) -> Option<&mut Compound> {
    match item.get_mut("components") {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

/// 1.21.4: a custom model number became a list of floats.
fn model_data_up(item: &mut Compound, _: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(n) = c.get_i64("minecraft:custom_model_data")
    {
        let mut m = Compound::new();
        // Model numbers are small whole numbers.
        #[allow(clippy::cast_precision_loss)]
        let f = n as f32;
        m.insert("floats", list(vec![Tag::Float(f)]));
        c.insert("minecraft:custom_model_data", Tag::Compound(m));
    }
}

fn model_data_down(item: &mut Compound, report: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(Tag::Compound(m)) = c.remove("minecraft:custom_model_data")
    {
        match m.get_list("floats").and_then(|f| f.items().first().cloned()) {
            Some(Tag::Float(f)) if m.len() == 1 => {
                // Back to the whole number it came from.
                #[allow(clippy::cast_possible_truncation)]
                let n = f.round() as i32;
                c.insert("minecraft:custom_model_data", Tag::Int(n));
            }
            _ => report.lose("custom model data beyond one number"),
        }
    }
}

/// Components `hide_additional_tooltip` hid before 1.21.5, which hides them by name since.
const ADDITIONAL: [&str; 17] = [
    "banner_patterns",
    "bees",
    "block_entity_data",
    "block_state",
    "bundle_contents",
    "charged_projectiles",
    "container",
    "container_loot",
    "firework_explosion",
    "fireworks",
    "instrument",
    "map_id",
    "painting/variant",
    "pot_decorations",
    "potion_contents",
    "tropical_fish/pattern",
    "written_book_content",
];

/// Components that had `show_in_tooltip` before 1.21.5.
const SHOWABLE: [&str; 9] = [
    "dyed_color",
    "unbreakable",
    "enchantments",
    "stored_enchantments",
    "trim",
    "attribute_modifiers",
    "can_break",
    "can_place_on",
    "jukebox_playable",
];

/// 1.21.5: text as NBT, enchantments without `levels`, what the tooltip
/// hides in `tooltip_display`, dyed colour as a number.
fn item_1_21_5_up(item: &mut Compound, _: &mut Report) {
    let Some(c) = components_mut(item) else { return };
    map_text(c, "minecraft:custom_name", text::to_nbt);
    map_text(c, "minecraft:item_name", text::to_nbt);
    map_text_list(c, "minecraft:lore", text::to_nbt);
    if let Some(Tag::Compound(book)) = c.get_mut("minecraft:written_book_content")
        && let Some(Tag::List(pages)) = book.get("pages").cloned()
    {
        let pages = pages
            .iter()
            .map(|p| match p {
                Tag::Compound(page) => {
                    let mut page = page.clone();
                    map_text(&mut page, "raw", text::to_nbt);
                    map_text(&mut page, "filtered", text::to_nbt);
                    Tag::Compound(page)
                }
                other => text::to_nbt(other),
            })
            .collect();
        book.insert("pages", list(pages));
    }
    let mut hidden: Vec<String> = Vec::new();
    for name in SHOWABLE {
        let key = format!("minecraft:{name}");
        if let Some(Tag::Compound(v)) = c.get_mut(&key)
            && let Some(show) = v.remove("show_in_tooltip")
            && show.as_i64() == Some(0)
        {
            hidden.push(key.clone());
        }
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(Tag::Compound(e)) = c.get(key).cloned()
            && let Some(levels) = e.get("levels")
        {
            c.insert(key, levels.clone());
        }
    }
    if let Some(Tag::Compound(d)) = c.get("minecraft:dyed_color").cloned()
        && let Some(rgb) = d.get("rgb")
    {
        c.insert("minecraft:dyed_color", rgb.clone());
    }
    if c.remove("minecraft:hide_additional_tooltip").is_some() {
        hidden.extend(ADDITIONAL.iter().map(|n| format!("minecraft:{n}")).filter(|k| c.contains_key(k)));
    }
    let hide_all = c.remove("minecraft:hide_tooltip").is_some();
    if !hidden.is_empty() || hide_all {
        let mut t = Compound::new();
        if hide_all {
            t.insert("hide_tooltip", Tag::Byte(1));
        }
        if !hidden.is_empty() {
            t.insert("hidden_components", list(hidden.into_iter().map(string).collect()));
        }
        c.insert("minecraft:tooltip_display", Tag::Compound(t));
    }
}

fn item_1_21_5_down(item: &mut Compound, report: &mut Report) {
    let Some(c) = components_mut(item) else { return };
    map_text(c, "minecraft:custom_name", text::to_json);
    map_text(c, "minecraft:item_name", text::to_json);
    map_text_list(c, "minecraft:lore", text::to_json);
    if let Some(Tag::Compound(book)) = c.get_mut("minecraft:written_book_content")
        && let Some(Tag::List(pages)) = book.get("pages").cloned()
    {
        let pages = pages
            .iter()
            .map(|p| match p {
                Tag::Compound(page) if page.contains_key("raw") => {
                    let mut page = page.clone();
                    map_text(&mut page, "raw", text::to_json);
                    map_text(&mut page, "filtered", text::to_json);
                    Tag::Compound(page)
                }
                other => {
                    let mut page = Compound::new();
                    page.insert("raw", text::to_json(other));
                    Tag::Compound(page)
                }
            })
            .collect();
        book.insert("pages", list(pages));
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(Tag::Compound(levels)) = c.get(key).cloned() {
            let mut e = Compound::new();
            e.insert("levels", Tag::Compound(levels));
            c.insert(key, Tag::Compound(e));
        }
    }
    if let Some(rgb) = c.get("minecraft:dyed_color").filter(|t| t.as_i64().is_some()).cloned() {
        let mut d = Compound::new();
        d.insert("rgb", rgb);
        c.insert("minecraft:dyed_color", Tag::Compound(d));
    }
    if let Some(Tag::Compound(t)) = c.remove("minecraft:tooltip_display") {
        if t.get_i64("hide_tooltip").unwrap_or(0) != 0 {
            c.insert("minecraft:hide_tooltip", Tag::Compound(Compound::new()));
        }
        let hidden: Vec<String> = t
            .get_list("hidden_components")
            .map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let mut additional = false;
        for key in hidden {
            let name = key.strip_prefix("minecraft:").unwrap_or(&key);
            if SHOWABLE.contains(&name) {
                if let Some(Tag::Compound(v)) = c.get_mut(&key) {
                    v.insert("show_in_tooltip", Tag::Byte(0));
                }
            } else if ADDITIONAL.contains(&name) {
                additional = true;
            } else {
                report.lose(format!("hiding {key} in the tooltip"));
            }
        }
        if additional {
            c.insert("minecraft:hide_additional_tooltip", Tag::Compound(Compound::new()));
        }
    }
}

fn rename_enchantments(item: &mut Compound, span: Span) {
    let fix = |levels: &Compound| {
        let mut out = Compound::new();
        for (k, v) in levels.iter() {
            out.insert(enchantment_id(k.as_str().unwrap_or_default(), span), v.clone());
        }
        out
    };
    if let Some(c) = components_mut(item) {
        for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
            match c.get(key).cloned() {
                Some(Tag::Compound(e)) if e.contains_key("levels") => {
                    if let Some(Tag::Compound(levels)) = e.get("levels") {
                        let mut e = e.clone();
                        e.insert("levels", Tag::Compound(fix(levels)));
                        c.insert(key, Tag::Compound(e));
                    }
                }
                Some(Tag::Compound(levels)) => {
                    c.insert(key, Tag::Compound(fix(&levels)));
                }
                _ => {}
            }
        }
    }
}

/// 1.20: the four lines and colour of a sign became its front, with an empty back.
fn sign_sides(data: &mut Compound) {
    let empty = || string(r#""""#);
    let side = |messages: Vec<Tag>, color: &str, glowing: bool| {
        let mut c = Compound::new();
        c.insert("messages", list(messages));
        c.insert("color", string(color));
        c.insert("has_glowing_text", Tag::Byte(i8::from(glowing)));
        Tag::Compound(c)
    };
    let lines: Vec<Tag> = (1..=4)
        .map(|i| data.remove(&format!("Text{i}")).filter(|t| t.as_str().is_some()).unwrap_or_else(empty))
        .collect();
    let color =
        data.remove("Color").and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_else(|| "black".into());
    let glowing = data.remove("GlowingText").and_then(|t| t.as_i64()).unwrap_or(0) != 0;
    for k in ["FilteredText1", "FilteredText2", "FilteredText3", "FilteredText4"] {
        data.remove(k);
    }
    data.insert("front_text", side(lines, &color, glowing));
    data.insert("back_text", side(vec![empty(), empty(), empty(), empty()], "black", false));
    data.insert("is_waxed", Tag::Byte(0));
}

/// Back to four lines: the front's; a back with text is lost.
fn sign_lines(data: &mut Compound, report: &mut Report) {
    let front = data.remove("front_text").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    if let Some(back) = data.remove("back_text").and_then(|t| t.as_compound().cloned()) {
        let blank = back.get_list("messages").is_none_or(|m| m.iter().all(text::is_empty));
        if !blank {
            report.lose("the back of a sign");
        }
    }
    if data.remove("is_waxed").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
        report.lose("a sign's wax");
    }
    let messages: Vec<Tag> = front.get_list("messages").map(|m| m.items().to_vec()).unwrap_or_default();
    for i in 0..4 {
        let line = messages.get(i).cloned().unwrap_or_else(|| string(r#""""#));
        data.insert(format!("Text{}", i + 1), line);
    }
    data.insert("Color", string(front.get_str("color").unwrap_or("black")));
    if front.get_i64("has_glowing_text").unwrap_or(0) != 0 {
        data.insert("GlowingText", Tag::Byte(1));
    }
}

const DYES: [&str; 16] = [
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

/// Banner pattern codes before 1.20.5 and the names they became.
const PATTERNS: [(&str, &str); 43] = [
    ("b", "base"),
    ("bl", "square_bottom_left"),
    ("br", "square_bottom_right"),
    ("tl", "square_top_left"),
    ("tr", "square_top_right"),
    ("bs", "stripe_bottom"),
    ("ts", "stripe_top"),
    ("ls", "stripe_left"),
    ("rs", "stripe_right"),
    ("cs", "stripe_center"),
    ("ms", "stripe_middle"),
    ("drs", "stripe_downright"),
    ("dls", "stripe_downleft"),
    ("ss", "small_stripes"),
    ("cr", "cross"),
    ("sc", "straight_cross"),
    ("bt", "triangle_bottom"),
    ("tt", "triangle_top"),
    ("bts", "triangles_bottom"),
    ("tts", "triangles_top"),
    ("ld", "diagonal_left"),
    ("rd", "diagonal_up_right"),
    ("lud", "diagonal_up_left"),
    ("rud", "diagonal_right"),
    ("mc", "circle"),
    ("mr", "rhombus"),
    ("vh", "half_vertical"),
    ("hh", "half_horizontal"),
    ("vhr", "half_vertical_right"),
    ("hhb", "half_horizontal_bottom"),
    ("bo", "border"),
    ("cbo", "curly_border"),
    ("gra", "gradient"),
    ("gru", "gradient_up"),
    ("bri", "bricks"),
    ("glb", "globe"),
    ("cre", "creeper"),
    ("sku", "skull"),
    ("flo", "flower"),
    ("moj", "mojang"),
    ("pig", "piglin"),
    ("flw", "flow"),
    ("gus", "guster"),
];

fn pattern_up(c: &Compound) -> Tag {
    let code = c.get_str("Pattern").unwrap_or("b");
    let name = PATTERNS.iter().find(|(k, _)| *k == code).map_or(code, |(_, v)| v);
    let color = c
        .get_i64("Color")
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| DYES.get(i))
        .copied()
        .unwrap_or("white");
    let mut out = Compound::new();
    out.insert("pattern", string(format!("minecraft:{name}")));
    out.insert("color", string(color));
    Tag::Compound(out)
}

fn pattern_down(c: &Compound, report: &mut Report) -> Option<Tag> {
    let name = c.get_str("pattern").unwrap_or_default().trim_start_matches("minecraft:");
    let Some((code, _)) = PATTERNS.iter().find(|(_, v)| *v == name) else {
        report.lose(format!("banner pattern {name}"));
        return None;
    };
    let color = DYES.iter().position(|d| Some(*d) == c.get_str("color")).unwrap_or(0);
    let mut out = Compound::new();
    out.insert("Pattern", string(code));
    out.insert("Color", Tag::Int(i32::try_from(color).unwrap_or(0)));
    Some(Tag::Compound(out))
}

const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

fn explosion_up(c: &Compound) -> Tag {
    let mut out = Compound::new();
    let shape = c
        .get_i64("Type")
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| SHAPES.get(i))
        .copied()
        .unwrap_or("small_ball");
    out.insert("shape", string(shape));
    if let Some(t) = c.get("Colors") {
        out.insert("colors", t.clone());
    }
    if let Some(t) = c.get("FadeColors") {
        out.insert("fade_colors", t.clone());
    }
    if c.get_i64("Trail").unwrap_or(0) != 0 {
        out.insert("has_trail", Tag::Byte(1));
    }
    if c.get_i64("Flicker").unwrap_or(0) != 0 {
        out.insert("has_twinkle", Tag::Byte(1));
    }
    Tag::Compound(out)
}

fn explosion_down(c: &Compound) -> Tag {
    let mut out = Compound::new();
    let shape = SHAPES.iter().position(|s| Some(*s) == c.get_str("shape")).unwrap_or(0);
    out.insert("Type", Tag::Byte(i8::try_from(shape).unwrap_or(0)));
    if let Some(t) = c.get("colors") {
        out.insert("Colors", t.clone());
    }
    if let Some(t) = c.get("fade_colors") {
        out.insert("FadeColors", t.clone());
    }
    if c.get_i64("has_trail").unwrap_or(0) != 0 {
        out.insert("Trail", Tag::Byte(1));
    }
    if c.get_i64("has_twinkle").unwrap_or(0) != 0 {
        out.insert("Flicker", Tag::Byte(1));
    }
    Tag::Compound(out)
}

/// `{levels: {id: level}}` from `[{id, lvl}]`, hidden from the tooltip when asked.
fn enchantments_up(list: &cubit_nbt::List, hidden: bool) -> Tag {
    let mut levels = Compound::new();
    for e in list.iter().filter_map(Tag::as_compound) {
        if let Some(id) = e.get_str("id") {
            let lvl = i32::try_from(e.get_i64("lvl").unwrap_or(1)).unwrap_or(1);
            levels.insert(id, Tag::Int(lvl));
        }
    }
    let mut out = Compound::new();
    out.insert("levels", Tag::Compound(levels));
    if hidden {
        out.insert("show_in_tooltip", Tag::Byte(0));
    }
    Tag::Compound(out)
}

fn enchantments_down(c: &Compound) -> (Tag, bool) {
    let mut items = Vec::new();
    if let Some(levels) = c.get_compound("levels") {
        for (k, v) in levels.iter() {
            let mut e = Compound::new();
            e.insert("id", Tag::String(k.clone()));
            e.insert("lvl", Tag::Short(i16::try_from(v.as_i64().unwrap_or(1)).unwrap_or(1)));
            items.push(Tag::Compound(e));
        }
    }
    (list(items), c.get_i64("show_in_tooltip") == Some(0))
}

fn raw(t: &Tag) -> Tag {
    let mut c = Compound::new();
    c.insert("raw", t.clone());
    Tag::Compound(c)
}

/// The block entity type an item's block makes, for `block_entity_data`.
fn block_entity_of(item_id: &str) -> Option<&'static str> {
    match cubit_registry::placed_block_entity(i32::MAX, item_id) {
        cubit_registry::PlacedBlockEntity::Of(kind) => Some(kind),
        _ => None,
    }
}

/// Tag keys the game turns into components that Cubit does not convert yet:
/// they are kept in `custom_data`, where the game would not look for them.
const NOT_CONVERTED: [&str; 8] = [
    "AttributeModifiers",
    "CanDestroy",
    "CanPlaceOn",
    "CustomPotionEffects",
    "custom_potion_effects",
    "Decorations",
    "BucketVariantTag",
    "Recipes",
];

/// 1.20.5: `{id, Count, tag}` became `{id, count, components}`.
fn componentize(item: &mut Compound, report: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let count = item.remove("Count").and_then(|t| t.as_i64()).unwrap_or(1);
    item.insert("count", Tag::Int(i32::try_from(count).unwrap_or(1)));
    let Some(Tag::Compound(mut tag)) = item.remove("tag") else { return };
    let mut c = Compound::new();
    let hide = tag.remove("HideFlags").and_then(|t| t.as_i64()).unwrap_or(0);
    let hidden = |bit: i64| hide & bit != 0;
    let put = |c: &mut Compound, k: &str, v: Tag| {
        c.insert(format!("minecraft:{k}"), v);
    };
    if let Some(Tag::Compound(mut display)) = tag.remove("display") {
        if let Some(name) = display.remove("Name") {
            put(&mut c, "custom_name", name);
        }
        if let Some(lore) = display.remove("Lore") {
            put(&mut c, "lore", lore);
        }
        if let Some(color) = display.remove("color") {
            let mut d = Compound::new();
            d.insert("rgb", color);
            if hidden(64) {
                d.insert("show_in_tooltip", Tag::Byte(0));
            }
            put(&mut c, "dyed_color", Tag::Compound(d));
        }
        if let Some(color) = display.remove("MapColor") {
            put(&mut c, "map_color", color);
        }
        if !display.is_empty() {
            tag.insert("display", Tag::Compound(display));
        }
    }
    if let Some(d) = tag.remove("Damage").and_then(|t| t.as_i64()).filter(|&d| d != 0) {
        put(&mut c, "damage", Tag::Int(i32::try_from(d).unwrap_or(0)));
    }
    if let Some(r) = tag.remove("RepairCost").and_then(|t| t.as_i64()).filter(|&r| r != 0) {
        put(&mut c, "repair_cost", Tag::Int(i32::try_from(r).unwrap_or(0)));
    }
    if tag.remove("Unbreakable").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
        let mut u = Compound::new();
        if hidden(4) {
            u.insert("show_in_tooltip", Tag::Byte(0));
        }
        put(&mut c, "unbreakable", Tag::Compound(u));
    }
    if let Some(Tag::List(e)) = tag.remove("Enchantments") {
        put(&mut c, "enchantments", enchantments_up(&e, hidden(1)));
    }
    if let Some(Tag::List(e)) = tag.remove("StoredEnchantments") {
        put(&mut c, "stored_enchantments", enchantments_up(&e, hidden(32)));
    }
    if let Some(m) = tag.remove("CustomModelData") {
        put(&mut c, "custom_model_data", m);
    }
    let potion = tag.remove("Potion");
    let potion_color = tag.remove("CustomPotionColor");
    if potion.is_some() || potion_color.is_some() {
        let mut p = Compound::new();
        if let Some(potion) = potion {
            p.insert("potion", potion);
        }
        if let Some(color) = potion_color {
            p.insert("custom_color", color);
        }
        put(&mut c, "potion_contents", Tag::Compound(p));
    }
    if id == "minecraft:written_book" {
        let mut b = Compound::new();
        if let Some(Tag::List(pages)) = tag.remove("pages") {
            b.insert("pages", list(pages.iter().map(raw).collect()));
        }
        if let Some(title) = tag.remove("title") {
            b.insert("title", raw(&title));
        }
        if let Some(author) = tag.remove("author") {
            b.insert("author", author);
        }
        if let Some(g) = tag.remove("generation").filter(|g| g.as_i64() != Some(0)) {
            b.insert("generation", Tag::Int(i32::try_from(g.as_i64().unwrap_or(0)).unwrap_or(0)));
        }
        if tag.remove("resolved").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
            b.insert("resolved", Tag::Byte(1));
        }
        for k in ["filtered_title", "filtered_pages"] {
            tag.remove(k);
        }
        put(&mut c, "written_book_content", Tag::Compound(b));
    } else if id == "minecraft:writable_book"
        && let Some(Tag::List(pages)) = tag.remove("pages")
    {
        let mut b = Compound::new();
        b.insert("pages", list(pages.iter().map(raw).collect()));
        tag.remove("filtered_pages");
        put(&mut c, "writable_book_content", Tag::Compound(b));
    }
    if let Some(Tag::Compound(f)) = tag.remove("Fireworks") {
        let mut out = Compound::new();
        out.insert("flight_duration", Tag::Byte(i8::try_from(f.get_i64("Flight").unwrap_or(0)).unwrap_or(0)));
        if let Some(e) = f.get_list("Explosions") {
            out.insert("explosions", list(e.iter().filter_map(Tag::as_compound).map(explosion_up).collect()));
        }
        put(&mut c, "fireworks", Tag::Compound(out));
    }
    if let Some(Tag::Compound(e)) = tag.remove("Explosion") {
        put(&mut c, "firework_explosion", explosion_up(&e));
    }
    if let Some(Tag::Compound(mut bet)) = tag.remove("BlockEntityTag") {
        if let Some(Tag::List(items)) = bet.remove("Items") {
            let slots = items
                .iter()
                .filter_map(Tag::as_compound)
                .map(|it| {
                    let mut it = it.clone();
                    let slot = it.remove("Slot").and_then(|t| t.as_i64()).unwrap_or(0);
                    let mut entry = Compound::new();
                    entry.insert("slot", Tag::Int(i32::try_from(slot).unwrap_or(0)));
                    entry.insert("item", Tag::Compound(it));
                    Tag::Compound(entry)
                })
                .collect();
            put(&mut c, "container", list(slots));
        }
        if let Some(Tag::List(p)) = bet.remove("Patterns") {
            put(
                &mut c,
                "banner_patterns",
                list(p.iter().filter_map(Tag::as_compound).map(pattern_up).collect()),
            );
        }
        if let Some(lock) = bet.remove("Lock").filter(|l| l.as_str().is_some_and(|s| !s.is_empty())) {
            put(&mut c, "lock", lock);
        }
        bet.remove("id");
        if !bet.is_empty() {
            if let Some(kind) = block_entity_of(&id) {
                bet.insert("id", string(kind));
            }
            put(&mut c, "block_entity_data", Tag::Compound(bet));
        }
    }
    if let Some(m) = tag.remove("map") {
        put(&mut c, "map_id", m);
    }
    if let Some(owner) = tag.remove("SkullOwner") {
        put(&mut c, "profile", profile_up(&owner));
    }
    if let Some(e) = tag.remove("EntityTag") {
        put(&mut c, "entity_data", e);
    }
    if let Some(Tag::Compound(trim)) = tag.remove("Trim") {
        let mut t = trim.clone();
        if hidden(128) {
            t.insert("show_in_tooltip", Tag::Byte(0));
        }
        put(&mut c, "trim", Tag::Compound(t));
    }
    tag.remove("Charged");
    if let Some(Tag::List(p)) = tag.remove("ChargedProjectiles") {
        put(&mut c, "charged_projectiles", Tag::List(p));
    }
    if id == "minecraft:bundle"
        && let Some(Tag::List(items)) = tag.remove("Items")
    {
        put(&mut c, "bundle_contents", Tag::List(items));
    }
    let lodestone_pos = tag.remove("LodestonePos");
    let lodestone_dim = tag.remove("LodestoneDimension");
    let tracked = tag.remove("LodestoneTracked");
    if lodestone_pos.is_some() || tracked.is_some() {
        let mut l = Compound::new();
        if let (Some(Tag::Compound(p)), Some(dim)) = (lodestone_pos, lodestone_dim) {
            let at = |k: &str| i32::try_from(p.get_i64(k).unwrap_or(0)).unwrap_or(0);
            let mut target = Compound::new();
            target.insert("pos", Tag::IntArray(vec![at("X"), at("Y"), at("Z")]));
            target.insert("dimension", dim);
            l.insert("target", Tag::Compound(target));
        }
        if tracked.and_then(|t| t.as_i64()) == Some(0) {
            l.insert("tracked", Tag::Byte(0));
        }
        put(&mut c, "lodestone_tracker", Tag::Compound(l));
    }
    if let Some(i) = tag.remove("instrument") {
        put(&mut c, "instrument", i);
    }
    if let Some(d) = tag.remove("DebugProperty") {
        put(&mut c, "debug_stick_state", d);
    }
    if hidden(32) && !c.contains_key("minecraft:stored_enchantments") {
        put(&mut c, "hide_additional_tooltip", Tag::Compound(Compound::new()));
    }
    for key in NOT_CONVERTED {
        if tag.contains_key(key) {
            report.lose(format!("{key} on items (kept as custom data)"));
        }
    }
    if !tag.is_empty() {
        put(&mut c, "custom_data", Tag::Compound(tag));
    }
    if !c.is_empty() {
        item.insert("components", Tag::Compound(c));
    }
}

fn profile_up(owner: &Tag) -> Tag {
    let mut out = Compound::new();
    match owner {
        Tag::String(name) => {
            out.insert("name", Tag::String(name.clone()));
        }
        Tag::Compound(o) => {
            if let Some(name) = o.get("Name") {
                out.insert("name", name.clone());
            }
            if let Some(id) = o.get("Id") {
                out.insert("id", id.clone());
            }
            if let Some(textures) = o.get_compound("Properties").and_then(|p| p.get_list("textures")) {
                let props = textures
                    .iter()
                    .filter_map(Tag::as_compound)
                    .map(|t| {
                        let mut p = Compound::new();
                        p.insert("name", string("textures"));
                        if let Some(v) = t.get("Value") {
                            p.insert("value", v.clone());
                        }
                        if let Some(s) = t.get("Signature") {
                            p.insert("signature", s.clone());
                        }
                        Tag::Compound(p)
                    })
                    .collect();
                out.insert("properties", list(props));
            }
        }
        _ => {}
    }
    Tag::Compound(out)
}

fn profile_down(p: &Compound) -> Tag {
    let mut out = Compound::new();
    if let Some(name) = p.get("name") {
        out.insert("Name", name.clone());
    }
    if let Some(id) = p.get("id") {
        out.insert("Id", id.clone());
    }
    if let Some(props) = p.get_list("properties") {
        let textures = props
            .iter()
            .filter_map(Tag::as_compound)
            .filter(|t| t.get_str("name") == Some("textures"))
            .map(|t| {
                let mut x = Compound::new();
                if let Some(v) = t.get("value") {
                    x.insert("Value", v.clone());
                }
                if let Some(s) = t.get("signature") {
                    x.insert("Signature", s.clone());
                }
                Tag::Compound(x)
            })
            .collect();
        let mut properties = Compound::new();
        properties.insert("textures", list(textures));
        out.insert("Properties", Tag::Compound(properties));
    }
    Tag::Compound(out)
}

/// Back to `{id, Count, tag}`: what a tag can say again; other components are lost.
fn decomponentize(item: &mut Compound, report: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let count = item.remove("count").and_then(|t| t.as_i64()).unwrap_or(1);
    item.insert("Count", Tag::Byte(i8::try_from(count.clamp(1, 127)).unwrap_or(1)));
    let Some(Tag::Compound(components)) = item.remove("components") else { return };
    let mut tag = Compound::new();
    let mut display = Compound::new();
    let mut hide = 0i64;
    for (key, value) in components.iter() {
        let key = key.as_str().unwrap_or_default();
        let name = key.strip_prefix("minecraft:").unwrap_or(key);
        let hidden = |v: &Tag| v.as_compound().and_then(|c| c.get_i64("show_in_tooltip")) == Some(0);
        match (name, value) {
            ("custom_name", v) => {
                display.insert("Name", v.clone());
            }
            ("lore", v) => {
                display.insert("Lore", v.clone());
            }
            ("dyed_color", Tag::Compound(d)) => {
                if let Some(rgb) = d.get("rgb") {
                    display.insert("color", rgb.clone());
                }
                if hidden(value) {
                    hide |= 64;
                }
            }
            ("map_color", v) => {
                display.insert("MapColor", v.clone());
            }
            ("damage", v) => {
                tag.insert("Damage", v.clone());
            }
            ("repair_cost", v) => {
                tag.insert("RepairCost", v.clone());
            }
            ("unbreakable", v) => {
                tag.insert("Unbreakable", Tag::Byte(1));
                if hidden(v) {
                    hide |= 4;
                }
            }
            ("enchantments" | "stored_enchantments", Tag::Compound(e)) => {
                let (l, h) = enchantments_down(e);
                let stored = name == "stored_enchantments";
                tag.insert(if stored { "StoredEnchantments" } else { "Enchantments" }, l);
                if h {
                    hide |= if stored { 32 } else { 1 };
                }
            }
            ("custom_model_data", v) => {
                tag.insert("CustomModelData", v.clone());
            }
            ("potion_contents", Tag::Compound(p)) => {
                if let Some(potion) = p.get("potion") {
                    tag.insert("Potion", potion.clone());
                }
                if let Some(color) = p.get("custom_color") {
                    tag.insert("CustomPotionColor", color.clone());
                }
                if p.contains_key("custom_effects") {
                    report.lose("custom potion effects");
                }
            }
            ("written_book_content", Tag::Compound(b)) => {
                let unraw = |t: &Tag| {
                    t.as_compound().and_then(|c| c.get("raw")).cloned().unwrap_or_else(|| t.clone())
                };
                if let Some(pages) = b.get_list("pages") {
                    tag.insert("pages", list(pages.iter().map(unraw).collect()));
                }
                if let Some(t) = b.get("title") {
                    tag.insert("title", unraw(t));
                }
                if let Some(a) = b.get("author") {
                    tag.insert("author", a.clone());
                }
                if let Some(g) = b.get("generation") {
                    tag.insert("generation", g.clone());
                }
                if b.get_i64("resolved").unwrap_or(0) != 0 {
                    tag.insert("resolved", Tag::Byte(1));
                }
            }
            ("writable_book_content", Tag::Compound(b)) => {
                let unraw = |t: &Tag| {
                    t.as_compound().and_then(|c| c.get("raw")).cloned().unwrap_or_else(|| t.clone())
                };
                if let Some(pages) = b.get_list("pages") {
                    tag.insert("pages", list(pages.iter().map(unraw).collect()));
                }
            }
            ("fireworks", Tag::Compound(f)) => {
                let mut out = Compound::new();
                out.insert(
                    "Flight",
                    Tag::Byte(i8::try_from(f.get_i64("flight_duration").unwrap_or(0)).unwrap_or(0)),
                );
                if let Some(e) = f.get_list("explosions") {
                    out.insert(
                        "Explosions",
                        list(e.iter().filter_map(Tag::as_compound).map(explosion_down).collect()),
                    );
                }
                tag.insert("Fireworks", Tag::Compound(out));
            }
            ("firework_explosion", Tag::Compound(e)) => {
                tag.insert("Explosion", explosion_down(e));
            }
            ("container" | "banner_patterns" | "lock" | "block_entity_data", _) => {}
            ("map_id", v) => {
                tag.insert("map", v.clone());
            }
            ("profile", Tag::Compound(p)) => {
                tag.insert("SkullOwner", profile_down(p));
            }
            ("entity_data", v) => {
                tag.insert("EntityTag", v.clone());
            }
            ("trim", Tag::Compound(t)) => {
                let mut t = t.clone();
                if t.remove("show_in_tooltip").and_then(|s| s.as_i64()) == Some(0) {
                    hide |= 128;
                }
                tag.insert("Trim", Tag::Compound(t));
            }
            ("charged_projectiles", Tag::List(p)) => {
                tag.insert("Charged", Tag::Byte(i8::from(!p.is_empty())));
                tag.insert("ChargedProjectiles", Tag::List(p.clone()));
            }
            ("bundle_contents", Tag::List(p)) => {
                tag.insert("Items", Tag::List(p.clone()));
            }
            ("lodestone_tracker", Tag::Compound(l)) => {
                if let Some(target) = l.get_compound("target") {
                    if let Some(Tag::IntArray(p)) = target.get("pos")
                        && p.len() == 3
                    {
                        let mut pos = Compound::new();
                        pos.insert("X", Tag::Int(p[0]));
                        pos.insert("Y", Tag::Int(p[1]));
                        pos.insert("Z", Tag::Int(p[2]));
                        tag.insert("LodestonePos", Tag::Compound(pos));
                    }
                    if let Some(d) = target.get("dimension") {
                        tag.insert("LodestoneDimension", d.clone());
                    }
                }
                tag.insert("LodestoneTracked", Tag::Byte(i8::from(l.get_i64("tracked") != Some(0))));
            }
            ("instrument", v) => {
                tag.insert("instrument", v.clone());
            }
            ("debug_stick_state", v) => {
                tag.insert("DebugProperty", v.clone());
            }
            ("hide_additional_tooltip", _) => hide |= 32,
            ("custom_data", Tag::Compound(d)) => {
                for (k, v) in d.iter() {
                    if !tag.contains_key(k.as_str().unwrap_or_default()) {
                        tag.insert(k.clone(), v.clone());
                    }
                }
            }
            _ => report.lose(format!("{key} on items")),
        }
    }
    // Block entity parts back into BlockEntityTag.
    let mut bet = components.get_compound("minecraft:block_entity_data").cloned().unwrap_or_default();
    bet.remove("id");
    if let Some(slots) = components.get_list("minecraft:container") {
        let items = slots
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|e| {
                let mut it = e.get_compound("item")?.clone();
                it.insert("Slot", Tag::Byte(i8::try_from(e.get_i64("slot").unwrap_or(0)).unwrap_or(0)));
                Some(Tag::Compound(it))
            })
            .collect();
        bet.insert("Items", list(items));
    }
    if let Some(p) = components.get_list("minecraft:banner_patterns") {
        bet.insert(
            "Patterns",
            list(p.iter().filter_map(Tag::as_compound).filter_map(|c| pattern_down(c, report)).collect()),
        );
    }
    if let Some(lock) = components.get("minecraft:lock").filter(|l| l.as_str().is_some()) {
        bet.insert("Lock", lock.clone());
    } else if components.contains_key("minecraft:lock") {
        report.lose("a lock on items");
    }
    if !bet.is_empty() {
        tag.insert("BlockEntityTag", Tag::Compound(bet));
    }
    if !display.is_empty() {
        tag.insert("display", Tag::Compound(display));
    }
    if hide != 0 {
        tag.insert("HideFlags", Tag::Int(i32::try_from(hide).unwrap_or(0)));
    }
    let _ = &id;
    if !tag.is_empty() {
        item.insert("tag", Tag::Compound(tag));
    }
}
