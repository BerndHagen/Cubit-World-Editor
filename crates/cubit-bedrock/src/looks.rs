//! What sets one entity of a type apart from another of it, converted
//! between the editions: its variant (a cat's coat, a horse's colour and
//! markings, a villager-less mob's kind), its colours (a sheep's wool, a
//! tropical fish's two), its size (a salmon), its climate and its voice
//! (a pig's, a wolf's), and its age.
//!
//! Java keeps each in a field of its own, of a form of its own (a registry
//! id, a name, a number, numbers packed into one). Bedrock keeps a variant,
//! mark variant, colour, second colour or size as a component that a
//! component group of the entity's definition sets: the record lists the
//! groups it has (`definitions`) and stores the value too (`Variant`,
//! `MarkVariant`, `Color`, `Color2`; none where it is 0). So Cubit sets one
//! by giving the entity the group that sets that value, in place of the
//! groups that set the same component, and stores the value with it; a
//! value no group sets (a dyed sheep's) is stored alone. A climate or a
//! voice is a property (`properties`), named as the game names it.
//!
//! The groups and properties are the game's (`cubit_registry::bedrock::
//! entity_groups`, `entity_property`); which Java value is which Bedrock
//! one is this file's, taken from both games: the numbers where both count
//! the same (a horse's colours, a llama's, a parrot's, a rabbit's, the dye
//! colours), the names where both name them (a frog's, an axolotl's), and
//! where they differ, what each game shows (Java's `black` cat is
//! Bedrock's tuxedo, and its `all_black`, the witch hut's cat, Bedrock's
//! `cat_black`; Java's `warm` zombie nautilus wears the coral skin).
//!
//! An entity is young in Java by its `Age` (below 0) or, for the zombies
//! and piglins, `IsBaby`; in Bedrock by `IsBaby` and the groups a young one
//! has, so a young one is made from the record the game stored for a new
//! young one of its type ([`cubit_registry::bedrock::EntityType::young`]).

use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

/// Where Bedrock keeps a component's value, and its kind there.
fn stored(component: &str) -> Option<(&'static str, TagKind)> {
    Some(match component {
        "variant" => ("Variant", TagKind::Int),
        "mark_variant" => ("MarkVariant", TagKind::Int),
        "color" => ("Color", TagKind::Byte),
        "color2" => ("Color2", TagKind::Byte),
        "skin_id" => ("SkinID", TagKind::Int),
        _ => return None,
    })
}

/// How Java keeps a value.
#[derive(Clone, Copy)]
enum Java {
    /// A registry id, `minecraft:` and a name; the names in the order of
    /// Bedrock's values.
    Id(&'static [&'static str]),
    /// A plain name, in the order of Bedrock's values.
    Name(&'static [&'static str]),
    /// A number, Bedrock's the same.
    Int,
    /// A byte, Bedrock's the same.
    Byte,
    /// A number, and Bedrock's for it: (Java, Bedrock).
    IntMap(&'static [(i32, i32)]),
    /// A byte, and Bedrock's for it.
    ByteMap(&'static [(i32, i32)]),
}

/// Where Bedrock keeps a value.
#[derive(Clone, Copy)]
enum Bedrock {
    /// A component that groups set (`variant`, `color`, ...).
    Component(&'static str),
    /// A size, set by a group of the given scale (Bedrock's values are
    /// thousandths: a salmon's 500, 1000, 1500).
    Scale,
    /// A property, and Java's names for Bedrock's where they differ.
    Property(&'static str, &'static [(&'static str, &'static str)]),
}

/// One thing that sets entities of the types apart.
struct Trait {
    java_types: &'static [&'static str],
    key: &'static str,
    java: Java,
    bedrock: Bedrock,
}

const DYES: Java = Java::Byte;
const SOUND: &[(&str, &str)] = &[("classic", "default"), ("angry", "mad")];
const OXIDATION: &[(&str, &str)] = &[("unaffected", "unoxidized")];
const NAUTILUS: &[(&str, &str)] = &[("temperate", "default"), ("warm", "coral")];

const TRAITS: &[Trait] = &[
    Trait {
        java_types: &["minecraft:cat"],
        key: "variant",
        java: Java::Id(&[
            "white",
            "black",
            "red",
            "siamese",
            "british_shorthair",
            "calico",
            "persian",
            "ragdoll",
            "tabby",
            "all_black",
            "jellie",
        ]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:wolf"],
        key: "variant",
        java: Java::Id(&[
            "pale", "ashen", "black", "chestnut", "rusty", "snowy", "spotted", "striped", "woods",
        ]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &[
            "minecraft:wolf",
            "minecraft:cat",
            "minecraft:pig",
            "minecraft:cow",
            "minecraft:chicken",
        ],
        key: "sound_variant",
        java: Java::Id(&[]),
        bedrock: Bedrock::Property("minecraft:sound_variant", SOUND),
    },
    Trait {
        java_types: &["minecraft:pig", "minecraft:cow", "minecraft:chicken"],
        key: "variant",
        java: Java::Id(&[]),
        bedrock: Bedrock::Property("minecraft:climate_variant", &[]),
    },
    Trait {
        java_types: &["minecraft:zombie_nautilus"],
        key: "variant",
        java: Java::Id(&[]),
        bedrock: Bedrock::Property("minecraft:variant", NAUTILUS),
    },
    Trait {
        java_types: &["minecraft:copper_golem"],
        key: "weather_state",
        java: Java::Name(&[]),
        bedrock: Bedrock::Property("minecraft:oxidation_level", OXIDATION),
    },
    Trait {
        java_types: &["minecraft:frog"],
        key: "variant",
        java: Java::Id(&["temperate", "cold", "warm"]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:fox"],
        key: "Type",
        java: Java::Name(&["red", "snow"]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:mooshroom"],
        key: "Type",
        java: Java::Name(&["red", "brown"]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:llama", "minecraft:trader_llama", "minecraft:parrot"],
        key: "Variant",
        java: Java::Int,
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:axolotl"],
        key: "Variant",
        // lucy, wild, gold, cyan, blue; Bedrock's lucy, cyan, gold, wild, blue.
        java: Java::IntMap(&[(0, 0), (1, 3), (2, 2), (3, 1), (4, 4)]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:rabbit"],
        key: "RabbitType",
        // Java's 99, the killer bunny, Bedrock has not.
        java: Java::IntMap(&[(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5)]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:sheep"],
        key: "Color",
        java: DYES,
        bedrock: Bedrock::Component("color"),
    },
    Trait {
        java_types: &["minecraft:shulker"],
        key: "Color",
        // Bedrock counts the dyes from black; 16 is undyed in both.
        java: Java::ByteMap(&[
            (0, 15),
            (1, 14),
            (2, 13),
            (3, 12),
            (4, 11),
            (5, 10),
            (6, 9),
            (7, 8),
            (8, 7),
            (9, 6),
            (10, 5),
            (11, 4),
            (12, 3),
            (13, 2),
            (14, 1),
            (15, 0),
            (16, 16),
        ]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:pufferfish"],
        key: "PuffState",
        java: Java::IntMap(&[(0, 0), (1, 1), (2, 2)]),
        bedrock: Bedrock::Component("variant"),
    },
    Trait {
        java_types: &["minecraft:salmon"],
        key: "type",
        java: Java::Name(&["small", "medium", "large"]),
        bedrock: Bedrock::Scale,
    },
];

/// A salmon's sizes, by Java's name's place: Bedrock's scales in thousandths.
const SALMON_SCALES: [i32; 3] = [500, 1000, 1500];

/// Java types that are young by `IsBaby`; the others that have young are by `Age`.
const YOUNG_BY_IS_BABY: &[&str] = &[
    "minecraft:zombie",
    "minecraft:husk",
    "minecraft:drowned",
    "minecraft:zombie_villager",
    "minecraft:zombified_piglin",
    "minecraft:piglin",
    "minecraft:zoglin",
];

/// The property by which a Bedrock bee carries nectar.
const NECTAR: &str = "minecraft:has_nectar";

/// The Java fields a type's look is kept in (each converted or named).
pub fn java_keys(java_type: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> =
        TRAITS.iter().filter(|t| t.java_types.contains(&java_type)).map(|t| t.key).collect();
    keys.extend(["Age", "AgeLocked", "ForcedAge", "IsBaby"]);
    match java_type {
        "minecraft:horse" => keys.push("Variant"),
        "minecraft:tropical_fish" => keys.push("Variant"),
        "minecraft:panda" => keys.extend(["MainGene", "HiddenGene"]),
        // Its horns are crate::states'.
        "minecraft:goat" => keys.push("IsScreamingGoat"),
        "minecraft:bee" => keys.push("HasNectar"),
        _ => {}
    }
    keys
}

// ----- Bedrock records

pub(crate) fn definitions(b: &Compound) -> Vec<String> {
    b.get_list("definitions")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_str)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn set_definitions(b: &mut Compound, list: &[String]) {
    let items: Vec<Tag> = list.iter().map(|s| Tag::String(s.as_str().into())).collect();
    let list = List::from_items(items).unwrap_or(List::empty(TagKind::String));
    crate::players::put_sorted(b, "definitions", Tag::List(list));
}

/// Whether the record has group `g` (`+g` in its definitions).
fn has_group(b: &Compound, g: &str) -> bool {
    definitions(b).iter().any(|d| d.strip_prefix('+') == Some(g))
}

/// The groups of `identifier` that set `component` and nothing else of an
/// entity's look (not a tropical fish's named kinds, which set four; not a
/// young one's size).
fn plain_groups(identifier: &str, component: &str) -> Vec<&'static table::EntityGroup> {
    let all: Vec<&'static table::EntityGroup> = table::entity_groups(identifier).collect();
    all.iter()
        .filter(|g| g.component == component)
        .filter(|g| !all.iter().any(|o| o.group == g.group && o.component != component))
        .copied()
        .collect()
}

/// Gives the record `b` of `identifier` the value `value` of `component`:
/// without every group that sets the component, with the one that sets the
/// value, and the value stored where the game stores it (and not stored
/// where it is 0, as the game does). Where no group sets the value (a sheep
/// dyed lime), the record keeps a group that gives it the component, as
/// one the game dyed keeps the group it had, and the value is stored over
/// it.
pub(crate) fn set_component(b: &mut Compound, identifier: &str, component: &str, value: f64) {
    // Not a young one's group, which sets its size too.
    let young: Vec<&str> =
        table::entity_groups(identifier).filter(|g| g.component == "is_baby").map(|g| g.group).collect();
    let setters: Vec<&'static table::EntityGroup> = table::entity_groups(identifier)
        .filter(|g| g.component == component && !young.contains(&g.group))
        .collect();
    let plain = plain_groups(identifier, component);
    let mut defs = definitions(b);
    if let Some(g) = plain.iter().find(|g| g.value == Some(value)) {
        defs.retain(|d| !setters.iter().any(|s| d.strip_prefix('+') == Some(s.group)));
        defs.push(format!("+{}", g.group));
    } else if !defs.iter().any(|d| plain.iter().any(|g| d.strip_prefix('+') == Some(g.group)))
        && let Some(g) = plain.first()
    {
        defs.retain(|d| !setters.iter().any(|s| d.strip_prefix('+') == Some(s.group)));
        defs.push(format!("+{}", g.group));
    }
    set_definitions(b, &defs);
    if let Some((key, kind)) = stored(component) {
        // The values are whole numbers below 256.
        #[allow(clippy::cast_possible_truncation)]
        let n = value as i32;
        if n == 0 {
            b.remove(key);
        } else {
            let tag = match kind {
                TagKind::Byte => Tag::Byte(i8::try_from(n).unwrap_or(0)),
                _ => Tag::Int(n),
            };
            crate::players::put_sorted(b, key, tag);
        }
    }
}

/// The value of `component` the record `b` of `identifier` has: the stored
/// one, else the one its groups set, else 0.
pub(crate) fn component_of(b: &Compound, identifier: &str, component: &str) -> f64 {
    if let Some((key, _)) = stored(component)
        && let Some(v) = b.get_i64(key)
    {
        #[allow(clippy::cast_precision_loss)]
        return v as f64;
    }
    table::entity_groups(identifier)
        .filter(|g| g.component == component)
        .find(|g| has_group(b, g.group))
        .and_then(|g| g.value)
        .unwrap_or(if component == "scale" { 1.0 } else { 0.0 })
}

fn property_of<'a>(b: &'a Compound, name: &str) -> Option<&'a str> {
    b.get_compound("properties")?.get_str(name)
}

fn set_property(b: &mut Compound, name: &str, value: &str) {
    let mut p = b.get_compound("properties").cloned().unwrap_or_default();
    crate::players::put_sorted(&mut p, name, Tag::String(value.into()));
    crate::players::put_sorted(b, "properties", Tag::Compound(p));
}

// ----- Java to Bedrock

/// Java's value of a trait as Bedrock's number; `None` where Bedrock has
/// none for it.
fn bedrock_number(java: Java, v: &Tag) -> Option<i32> {
    match java {
        Java::Id(names) => {
            let s = v.as_str()?;
            let name = s.strip_prefix("minecraft:").unwrap_or(s);
            names.iter().position(|n| *n == name).and_then(|i| i32::try_from(i).ok())
        }
        Java::Name(names) => {
            names.iter().position(|n| Some(*n) == v.as_str()).and_then(|i| i32::try_from(i).ok())
        }
        Java::Int | Java::Byte => v.as_i64().and_then(|n| i32::try_from(n).ok()),
        Java::IntMap(map) | Java::ByteMap(map) => {
            let n = v.as_i64()?;
            map.iter().find(|(j, _)| i64::from(*j) == n).map(|(_, b)| *b)
        }
    }
}

/// Java's value as a Bedrock property's: its name without `minecraft:`,
/// renamed where the editions name it differently.
fn bedrock_property_value(names: &[(&str, &'static str)], v: &Tag) -> Option<String> {
    let s = v.as_str()?;
    let name = s.strip_prefix("minecraft:").unwrap_or(s);
    Some(names.iter().find(|(j, _)| *j == name).map_or(name, |(_, b)| b).to_owned())
}

/// Whether a Java entity of `java_type` is young.
pub fn java_is_young(java_type: &str, j: &Compound) -> bool {
    if YOUNG_BY_IS_BABY.contains(&java_type) {
        j.get_i64("IsBaby") == Some(1)
    } else {
        java_type == "minecraft:tadpole" || j.get_i64("Age").is_some_and(|a| a < 0)
    }
}

/// Gives the Bedrock record `b` (made from the new one, or the new young
/// one, of its type) the look and age of the Java entity `j`; names in
/// `left_out` what Bedrock cannot take.
pub fn to_bedrock(java_type: &str, j: &Compound, b: &mut Compound, left_out: &mut Vec<String>) {
    let identifier = b.get_str("identifier").unwrap_or_default().to_owned();
    for t in TRAITS.iter().filter(|t| t.java_types.contains(&java_type)) {
        let Some(v) = j.get(t.key) else { continue };
        match t.bedrock {
            Bedrock::Component(component) => match bedrock_number(t.java, v) {
                Some(n) => set_component(b, &identifier, component, f64::from(n)),
                None => left_out.push(format!("{java_type} {} {}", t.key, show(v))),
            },
            Bedrock::Scale => match bedrock_number(t.java, v)
                .and_then(|i| SALMON_SCALES.get(usize::try_from(i).ok()?))
            {
                Some(&thousandths) => set_component(b, &identifier, "scale", f64::from(thousandths) / 1000.0),
                None => left_out.push(format!("{java_type} {} {}", t.key, show(v))),
            },
            Bedrock::Property(name, renames) => {
                match (bedrock_property_value(renames, v), table::entity_property(&identifier, name)) {
                    (Some(value), Some(p)) if p.values.contains(&value.as_str()) => {
                        set_property(b, name, &value)
                    }
                    _ => left_out.push(format!("{java_type} {} {}", t.key, show(v))),
                }
            }
        }
    }
    match java_type {
        "minecraft:horse" => {
            if let Some(v) = j.get_i64("Variant") {
                #[allow(clippy::cast_precision_loss)]
                {
                    set_component(b, &identifier, "variant", (v & 0xFF) as f64);
                    set_component(b, &identifier, "mark_variant", ((v >> 8) & 0xFF) as f64);
                }
            }
        }
        "minecraft:tropical_fish" => {
            if let Some(v) = j.get_i64("Variant") {
                // Size, pattern, base colour, pattern colour: a byte each, from the lowest.
                let part = |n: u32| f64::from(u8::try_from((v >> (8 * n)) & 0xFF).unwrap_or(0));
                set_component(b, &identifier, "variant", part(0));
                set_component(b, &identifier, "mark_variant", part(1));
                set_component(b, &identifier, "color", part(2));
                set_component(b, &identifier, "color2", part(3));
            }
        }
        "minecraft:bee" => {
            if let Some(nectar) = j.get_i64("HasNectar") {
                let mut p = b.get_compound("properties").cloned().unwrap_or_default();
                p.insert(NECTAR, Tag::Byte(i8::from(nectar != 0)));
                crate::players::put_sorted(b, "properties", Tag::Compound(p));
            }
        }
        "minecraft:panda" => panda_to_bedrock(j, b, &identifier, left_out),
        "minecraft:goat" => {
            let screamer = j.get_i64("IsScreamingGoat") == Some(1);
            set_component(b, &identifier, "variant", if screamer { 1.0 } else { 0.0 });
            // A screamer rams and is milked as one.
            let (from, to) = if screamer { ("_default", "_screamer") } else { ("_screamer", "_default") };
            let defs: Vec<String> = definitions(b)
                .into_iter()
                .map(|d| match d.strip_suffix(from) {
                    Some(stem) if stem.starts_with("+ram") || stem.starts_with("+interact") => {
                        format!("{stem}{to}")
                    }
                    _ => d,
                })
                .collect();
            set_definitions(b, &defs);
        }
        _ => {}
    }
    if java_is_young(java_type, j) {
        if b.get_i64("IsBaby") != Some(1) {
            left_out.push(format!("{java_type} young"));
        } else if b.contains_key("Age") {
            // Java's tadpole counts up to its growing; Bedrock's young count up to 0, as Java's other young.
            let age = j.get_i64("Age").unwrap_or(-24000);
            let age = if java_type == "minecraft:tadpole" { age - 24000 } else { age };
            b.insert("Age", Tag::Int(i32::try_from(age.min(-1)).unwrap_or(-24000)));
            if b.contains_key("GrowthPaused") {
                b.insert("GrowthPaused", Tag::Byte(i8::from(j.get_i64("AgeLocked") == Some(1))));
            }
        }
    }
}

/// Bedrock's panda genes: an allele for each of Java's genes (the main
/// allele 0 to 3 a dominant gene; weak and brown show where both alleles
/// are of them; 10 to 15 normal), and the gene shown.
const PANDA_GENES: [(&str, i32); 7] = [
    ("lazy", 0),
    ("worried", 1),
    ("playful", 2),
    ("aggressive", 3),
    ("weak", 4),
    ("brown", 8),
    ("normal", 10),
];

fn panda_gene(allele: i64) -> &'static str {
    match allele {
        0 => "lazy",
        1 => "worried",
        2 => "playful",
        3 => "aggressive",
        4..=7 => "weak",
        8 | 9 => "brown",
        _ => "normal",
    }
}

/// Bedrock's variant for the gene a panda shows (Java's rule: a recessive
/// gene, weak or brown, only where both are it; else the main one).
fn panda_shown(main: &str, hidden: &str) -> i32 {
    let shown = if matches!(main, "weak" | "brown") && main != hidden { "normal" } else { main };
    ["normal", "lazy", "worried", "playful", "brown", "weak", "aggressive"]
        .iter()
        .position(|g| *g == shown)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(0)
}

fn panda_to_bedrock(j: &Compound, b: &mut Compound, identifier: &str, left_out: &mut Vec<String>) {
    let (Some(main), Some(hidden)) = (j.get_str("MainGene"), j.get_str("HiddenGene")) else { return };
    let allele = |g: &str| PANDA_GENES.iter().find(|(n, _)| *n == g).map(|(_, a)| *a);
    let (Some(m), Some(h)) = (allele(main), allele(hidden)) else {
        left_out.push(format!("minecraft:panda genes {main} {hidden}"));
        return;
    };
    let mut gene = Compound::new();
    gene.insert("HiddenAllele", Tag::Int(h));
    gene.insert("MainAllele", Tag::Int(m));
    let genes = List::from_items(vec![Tag::Compound(gene)]).unwrap_or(List::empty(TagKind::Compound));
    crate::players::put_sorted(b, "GeneArray", Tag::List(genes));
    set_component(b, identifier, "variant", f64::from(panda_shown(main, hidden)));
}

// ----- Bedrock to Java

fn java_value(java: Java, n: i64) -> Option<Tag> {
    let i = usize::try_from(n).ok();
    match java {
        Java::Id(names) => Some(Tag::String(format!("minecraft:{}", names.get(i?)?).as_str().into())),
        Java::Name(names) => Some(Tag::String((*names.get(i?)?).into())),
        Java::Int => Some(Tag::Int(i32::try_from(n).ok()?)),
        Java::Byte => Some(Tag::Byte(i8::try_from(n).ok()?)),
        Java::IntMap(map) => map.iter().find(|(_, b)| i64::from(*b) == n).map(|(j, _)| Tag::Int(*j)),
        Java::ByteMap(map) => map
            .iter()
            .find(|(_, b)| i64::from(*b) == n)
            .and_then(|(j, _)| Some(Tag::Byte(i8::try_from(*j).ok()?))),
    }
}

/// Gives the Java entity `j` of `java_type` the look and age of the Bedrock
/// record `b`; names in `left_out` what Java cannot take. Returns the
/// Bedrock fields it converted.
pub fn to_java(
    java_type: &str,
    b: &Compound,
    j: &mut Compound,
    left_out: &mut Vec<String>,
) -> Vec<&'static str> {
    let identifier = b.get_str("identifier").unwrap_or_default();
    let mut handled = vec!["IsBaby", "Age", "GrowthPaused", "definitions", "properties"];
    for t in TRAITS.iter().filter(|t| t.java_types.contains(&java_type)) {
        match t.bedrock {
            Bedrock::Component(component) => {
                // The numbers are whole.
                #[allow(clippy::cast_possible_truncation)]
                let n = component_of(b, identifier, component) as i64;
                match java_value(t.java, n) {
                    Some(v) => {
                        j.insert(t.key, v);
                    }
                    None => left_out.push(format!("{java_type} {component} {n}")),
                }
                if let Some((key, _)) = stored(component) {
                    handled.push(key);
                }
            }
            Bedrock::Scale => {
                #[allow(clippy::cast_possible_truncation)]
                let thousandths = (component_of(b, identifier, "scale") * 1000.0).round() as i32;
                match SALMON_SCALES.iter().position(|s| *s == thousandths) {
                    Some(i) => {
                        if let Some(v) = java_value(t.java, i64::try_from(i).unwrap_or(1)) {
                            j.insert(t.key, v);
                        }
                    }
                    None => left_out.push(format!("{java_type} scale {thousandths}/1000")),
                }
            }
            Bedrock::Property(name, renames) => {
                let Some(value) = property_of(b, name) else { continue };
                let java = renames.iter().find(|(_, bv)| *bv == value).map_or(value, |(jv, _)| jv);
                let v = match t.java {
                    Java::Name(_) => java.to_owned(),
                    _ => format!("minecraft:{java}"),
                };
                j.insert(t.key, Tag::String(v.as_str().into()));
            }
        }
    }
    match java_type {
        "minecraft:horse" => {
            #[allow(clippy::cast_possible_truncation)]
            let v = component_of(b, identifier, "variant") as i32
                | (component_of(b, identifier, "mark_variant") as i32) << 8;
            j.insert("Variant", Tag::Int(v));
            handled.extend(["Variant", "MarkVariant"]);
        }
        "minecraft:tropical_fish" => {
            #[allow(clippy::cast_possible_truncation)]
            let part = |c: &str, n: u32| (component_of(b, identifier, c) as i32 & 0xFF) << (8 * n);
            j.insert(
                "Variant",
                Tag::Int(part("variant", 0) | part("mark_variant", 1) | part("color", 2) | part("color2", 3)),
            );
            handled.extend(["Variant", "MarkVariant", "Color", "Color2"]);
        }
        "minecraft:bee" => {
            let nectar = b.get_compound("properties").and_then(|p| p.get_i64(NECTAR)).unwrap_or(0);
            j.insert("HasNectar", Tag::Byte(i8::from(nectar != 0)));
        }
        "minecraft:panda" => {
            if let Some(gene) =
                b.get_list("GeneArray").and_then(|l| l.iter().next()).and_then(Tag::as_compound)
            {
                let main = panda_gene(gene.get_i64("MainAllele").unwrap_or(10));
                let hidden = panda_gene(gene.get_i64("HiddenAllele").unwrap_or(10));
                j.insert("MainGene", Tag::String(main.into()));
                j.insert("HiddenGene", Tag::String(hidden.into()));
            }
            handled.extend(["GeneArray", "Variant"]);
        }
        "minecraft:goat" => {
            j.insert("IsScreamingGoat", Tag::Byte(i8::from(component_of(b, identifier, "variant") == 1.0)));
            handled.extend(["Variant", "GeneArray"]);
        }
        _ => {}
    }
    if b.get_i64("IsBaby") == Some(1) {
        if YOUNG_BY_IS_BABY.contains(&java_type) {
            j.insert("IsBaby", Tag::Byte(1));
        } else {
            let age = b.get_i64("Age").filter(|a| *a < 0).unwrap_or(-24000);
            let age = if java_type == "minecraft:tadpole" { age + 24000 } else { age };
            j.insert("Age", Tag::Int(i32::try_from(age).unwrap_or(-24000)));
            if b.get_i64("GrowthPaused") == Some(1) {
                j.insert("AgeLocked", Tag::Byte(1));
            }
        }
    }
    handled
}

fn show(v: &Tag) -> String {
    cubit_nbt::snbt::to_snbt(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panda_genes_show_as_in_both_games() {
        assert_eq!(panda_shown("brown", "brown"), 4);
        assert_eq!(panda_shown("brown", "lazy"), 0);
        assert_eq!(panda_shown("aggressive", "normal"), 6);
        for (g, a) in PANDA_GENES {
            assert_eq!(panda_gene(i64::from(a)), g);
        }
    }

    #[test]
    fn every_bedrock_component_value_named_here_has_its_group() {
        // A value without a group would be stored alone; only dyes a sheep's groups lack may be.
        for t in TRAITS {
            let Bedrock::Component(component) = t.bedrock else { continue };
            for java_type in t.java_types {
                let Some(identifier) = table::entity_of_java(java_type).and_then(|e| e.bedrock) else {
                    panic!("{java_type} has no Bedrock type")
                };
                let numbers: Vec<i32> = match t.java {
                    Java::Id(n) | Java::Name(n) => (0..i32::try_from(n.len()).unwrap()).collect(),
                    Java::IntMap(m) | Java::ByteMap(m) => m.iter().map(|(_, b)| *b).collect(),
                    Java::Int | Java::Byte => (0..4).collect(),
                };
                for n in numbers {
                    let has =
                        plain_groups(identifier, component).iter().any(|g| g.value == Some(f64::from(n)));
                    assert!(
                        has || *java_type == "minecraft:sheep",
                        "{identifier} {component} {n} has no group"
                    );
                }
            }
        }
    }
}
