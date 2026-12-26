//! Bedrock block states and biomes read as Java's, so a Bedrock world is
//! drawn with the Java game's models and handled by the same tools.
//!
//! The tables (`data/bedrock-<version>.block-map.txt` and `.biome-map.txt`) are written by
//! `tools/registry/bedrock.mjs` from GeyserMC's mappings for Bedrock
//! [`BEDROCK_VERSION`] and Java [`JAVA_VERSION`]. A state is looked up by
//! its name and properties, sorted, with Bedrock's bytes as 0 and 1. A
//! state the table lacks (written by another Bedrock version, with a
//! property more or less) takes the table's state of the same block that
//! shares the most property values; a block the table lacks takes the Java
//! block of the same name, if Java has one, in its default state.
//!
//! Writing goes the other way ([`bedrock_state`]): a Java state the block
//! map names is written as the Bedrock state it is named for, so it reads
//! back as itself; any other (`data/bedrock-<version>.java-map.txt`) as the
//! Bedrock state the game has for it, which reads back as the Java state
//! that stands for it. What Bedrock keeps outside the state is not in it:
//! water, the second layer's block, for `waterlogged`; a banner's colour, a
//! note block's note, a chest's pairing and a head's rotation, in block
//! entities; what the game works out as it runs (`powered`, a leaf's
//! `distance`).
//!
//! Three more tables are the game's own answers, asked of the Bedrock
//! server: which blocks its height map passes over ([`counts_for_height`]),
//! which keep the water they are placed in ([`holds_water`]), and which
//! blocks of the mappings it does not have ([`in_game`]). Each property's values are
//! stored as the kind `data/bedrock-<version>.state-types.txt` names.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;

/// The Bedrock version the tables are for.
pub const BEDROCK_VERSION: &str = "1.26.70";
/// The Java version Bedrock states are read as.
pub const JAVA_VERSION: &str = "26.4.1";
/// Its data version, which decides the Java tables used with a Bedrock world.
pub const JAVA_DATA_VERSION: i32 = 5141;

const BLOCKS: &str = include_str!("../data/bedrock-1.26.70.block-map.txt");
const BIOMES: &str = include_str!("../data/bedrock-1.26.70.biome-map.txt");
const JAVA_MAP: &str = include_str!("../data/bedrock-1.26.70.java-map.txt");
const STATE_TYPES: &str = include_str!("../data/bedrock-1.26.70.state-types.txt");
const HEIGHT_SKIP: &str = include_str!("../data/bedrock-1.26.70.height-skip.txt");
const NOT_IN_GAME: &str = include_str!("../data/bedrock-1.26.70.not-in-game.txt");
const HOLDS_WATER: &str = include_str!("../data/bedrock-1.26.70.holds-water.txt");
const ENTITY_OFFSETS: &str = include_str!("../data/bedrock-1.26.70.entity-offsets.txt");
const ENCHANTMENTS: &str = include_str!("../data/bedrock-1.26.70.enchantment-numbers.txt");
const GAME_RULES: &str = include_str!("../data/bedrock-1.26.70.rules.txt");
const RECIPES: &str = include_str!("../data/bedrock-1.26.70.recipes.txt");
const ITEMS: &str = include_str!("../data/bedrock-1.26.70.item-stacks.txt");
const CLASHES: &str = include_str!("../data/bedrock-1.26.70.enchantment-clashes.txt");
const ENTITY_TYPES: &str = include_str!("../data/bedrock-1.26.70.entity-types.txt");
const ENTITY_GROUPS: &str = include_str!("../data/bedrock-1.26.70.entity-groups.txt");
const ENTITY_PROPERTIES: &str = include_str!("../data/bedrock-1.26.70.entity-properties.txt");
const ENTITY_SEATS: &str = include_str!("../data/bedrock-1.26.70.entity-seats.txt");
const ENTITY_STATES: &str = include_str!("../data/bedrock-1.26.70.entity-states.txt");
const BLOCK_ENTITIES: &str = include_str!("../data/bedrock-1.26.70.block-entities.txt");

struct Table {
    exact: HashMap<&'static str, &'static str>,
    /// For each Bedrock name, its states' properties (`k=v` each) and Java states.
    by_name: HashMap<&'static str, Vec<(Vec<&'static str>, &'static str)>>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut by_name: HashMap<&str, Vec<(Vec<&str>, &str)>> = HashMap::new();
        for line in BLOCKS.lines() {
            let Some((bedrock, java)) = line.split_once('\t') else { continue };
            exact.insert(bedrock, java);
            let (name, props) = match bedrock.split_once('[') {
                Some((n, p)) => (n, p.trim_end_matches(']').split(',').collect()),
                None => (bedrock, Vec::new()),
            };
            by_name.entry(name).or_default().push((props, java));
        }
        Table { exact, by_name }
    })
}

/// The lookup key of a Bedrock state: `name[k=v,...]`, properties sorted.
pub fn key(name: &str, properties: &[(String, String)]) -> String {
    if properties.is_empty() {
        return name.to_owned();
    }
    let mut pairs: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.sort();
    format!("{name}[{}]", pairs.join(","))
}

/// Whether the block map has a block of the name.
pub fn is_known(name: &str) -> bool {
    table().by_name.contains_key(name)
}

/// Bedrock's item frames, which are blocks there and entities in Java.
pub const FRAME: &str = "minecraft:frame";
pub const GLOW_FRAME: &str = "minecraft:glow_frame";
const FRAME_FACINGS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// A Bedrock frame read as a block of its own name with what its state says
/// in Java's words, so that it can be copied and turned as any other.
fn frame(name: &str, properties: &[(String, String)]) -> BlockState {
    let of = |key: &str| properties.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str());
    let facing = of("facing_direction").parse().ok().and_then(|n: usize| FRAME_FACINGS.get(n));
    let bit = |key: &str| if matches!(of(key), "1" | "true") { "true" } else { "false" };
    let mut state = BlockState::new(name);
    state.properties = [
        ("facing", *facing.unwrap_or(&"south")),
        ("map", bit("item_frame_map_bit")),
        ("photo", bit("item_frame_photo_bit")),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .into();
    state
}

/// The Bedrock state of a frame as [`frame`] reads it.
fn frame_state(name: &'static str, state: &BlockState) -> BedrockState {
    let facing = FRAME_FACINGS.iter().position(|f| state.property("facing") == Some(f)).unwrap_or(3);
    let bit = |key: &str| Value::Byte(i8::from(state.property(key) == Some("true")));
    let properties = vec![
        ("facing_direction", Value::Int(i32::try_from(facing).unwrap_or(3))),
        ("item_frame_map_bit", bit("map")),
        ("item_frame_photo_bit", bit("photo")),
    ];
    BedrockState { name, properties }
}

/// The Java state a Bedrock state is read as; `None` for a block Java does
/// not have. A frame, an entity in Java, is read under its own name.
pub fn java_state(name: &str, properties: &[(String, String)]) -> Option<BlockState> {
    if matches!(name, FRAME | GLOW_FRAME) {
        return Some(frame(name, properties));
    }
    let t = table();
    let java = match t.exact.get(key(name, properties).as_str()) {
        Some(java) => *java,
        None => {
            let wanted: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
            match t.by_name.get(name) {
                Some(states) => {
                    let shared =
                        |props: &[&str]| props.iter().filter(|p| wanted.iter().any(|w| w == *p)).count();
                    states.iter().max_by_key(|(props, _)| shared(props)).map(|(_, java)| *java)?
                }
                None => {
                    return crate::knows(JAVA_DATA_VERSION, name).then(|| {
                        let mut state = BlockState::new(name);
                        state.properties = crate::default_properties(JAVA_DATA_VERSION, name)
                            .unwrap_or_default()
                            .iter()
                            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                            .collect();
                        state
                    });
                }
            }
        }
    };
    java.parse().ok()
}

/// A Bedrock property's value, as the game stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Byte(i8),
    Int(i32),
    String(&'static str),
}

/// A Bedrock block state to write: its name, and its properties sorted by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockState {
    pub name: &'static str,
    pub properties: Vec<(&'static str, Value)>,
}

/// The Java state each Bedrock state is written for, the other way round
/// from the block map, plus the Java states it does not name.
fn writing() -> &'static HashMap<String, &'static str> {
    static TABLE: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut out = HashMap::new();
        // The block map is Bedrock, then Java; the Java map Java, then Bedrock.
        for (bedrock, java) in BLOCKS.lines().filter_map(|l| l.split_once('\t')) {
            out.insert(java_key(java), bedrock);
        }
        for (java, bedrock) in JAVA_MAP.lines().filter_map(|l| l.split_once('\t')) {
            out.insert(java_key(java), bedrock);
        }
        out
    })
}

/// Every Java state the tables write, in no order.
pub fn java_states() -> impl Iterator<Item = &'static str> {
    writing().keys().map(String::as_str)
}

/// A Java state's text with its properties sorted, as the tables are keyed.
fn java_key(text: &str) -> String {
    match text.split_once('[') {
        Some((name, props)) => {
            let mut pairs: Vec<&str> = props.trim_end_matches(']').split(',').collect();
            pairs.sort_unstable();
            format!("{name}[{}]", pairs.join(","))
        }
        None => text.to_owned(),
    }
}

fn state_types() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| STATE_TYPES.lines().filter_map(|l| l.split_once(' ')).collect())
}

/// The Bedrock state a Java state (of [`JAVA_VERSION`], every property
/// given) is written as; `None` for a state the tables do not have.
pub fn bedrock_state(java: &BlockState) -> Option<BedrockState> {
    if let Some(name) = [FRAME, GLOW_FRAME].into_iter().find(|n| *n == java.name) {
        return Some(frame_state(name, java));
    }
    let mut pairs: Vec<String> = java.properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.sort_unstable();
    let key =
        if pairs.is_empty() { java.name.clone() } else { format!("{}[{}]", java.name, pairs.join(",")) };
    let text = *writing().get(&key)?;
    let (name, props) = match text.split_once('[') {
        Some((n, p)) => (n, p.trim_end_matches(']').split(',').collect::<Vec<_>>()),
        None => (text, Vec::new()),
    };
    let types = state_types();
    let properties = props
        .into_iter()
        .map(|p| {
            let (k, v) = p.split_once('=')?;
            let value = match *types.get(k)? {
                "byte" => Value::Byte(v.parse().ok()?),
                "int" => Value::Int(v.parse().ok()?),
                _ => Value::String(v),
            };
            Some((k, value))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(BedrockState { name, properties })
}

/// Whether the game has a Bedrock block the tables name: a few it does not
/// (`data/bedrock-<version>.not-in-game.txt`, asked of the game by
/// `tools/registry/bedrock-known.mjs`), a moving piston's block, which stands
/// only while it moves, and `unknown`, which the mappings give for Java's
/// test blocks. Cubit does not write those.
pub fn in_game(name: &str) -> bool {
    static TABLE: OnceLock<std::collections::HashSet<&'static str>> = OnceLock::new();
    !TABLE.get_or_init(|| NOT_IN_GAME.lines().filter(|l| !l.is_empty()).collect()).contains(name)
}

/// Whether Bedrock has a block for a Java state of the tables' form.
pub fn has_block(java: &BlockState) -> bool {
    bedrock_state(&crate::complete(java, JAVA_DATA_VERSION)).is_some_and(|b| in_game(b.name))
}

/// Whether a Bedrock block keeps the water it is placed in, in its
/// position's second layer, as the game places it
/// (`data/bedrock-<version>.holds-water.txt`, asked of the game by
/// `tools/registry/bedrock-known.mjs`): a skull or a chest does, stone and a
/// torch do not.
pub fn holds_water(name: &str) -> bool {
    static TABLE: OnceLock<std::collections::HashSet<&'static str>> = OnceLock::new();
    TABLE.get_or_init(|| HOLDS_WATER.lines().filter(|l| !l.is_empty()).collect()).contains(name)
}

/// Whether a chunk's height map counts a Bedrock block: the game passes
/// over blocks light goes through, such as grass, flowers and snow layers
/// (`data/bedrock-<version>.height-skip.txt`, asked of the game by
/// `tools/registry/bedrock-heights.mjs`), whatever their state. Air never
/// counts; a block the table does not know does. Water in a position's
/// second layer counts too: that is the caller's to look at.
pub fn counts_for_height(name: &str) -> bool {
    static TABLE: OnceLock<std::collections::HashSet<&'static str>> = OnceLock::new();
    let skip = TABLE.get_or_init(|| HEIGHT_SKIP.lines().filter(|l| !l.is_empty()).collect());
    name != "minecraft:air" && !skip.contains(name)
}

/// How far above its feet the game stores an entity of a type in its
/// `Pos`: boats 0.375, minecarts 0.35, items 0.125, most others nothing
/// (`data/bedrock-<version>.entity-offsets.txt`, measured in the game by
/// `tools/registry/bedrock-entity-offsets.mjs`; types it could not measure,
/// such as those that fly, are taken as stored at their feet, as every
/// measured type that walks is).
pub fn entity_height_offset(identifier: &str) -> f32 {
    static TABLE: OnceLock<HashMap<&'static str, f32>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            ENTITY_OFFSETS
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once(' '))
                .filter_map(|(t, v)| Some((t, v.parse().ok()?)))
                .collect()
        })
        .get(identifier)
        .copied()
        .unwrap_or(0.0)
}

/// A Bedrock enchantment: the number items store it as, its name as the
/// game names it (such as `sharpness`; `binding` and `vanishing` for Java's
/// curses), and its highest level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Enchantment {
    pub number: i16,
    pub name: &'static str,
    pub max_level: u8,
}

/// Every Bedrock enchantment, by number (`data/bedrock-<version>.enchantment-numbers.txt`,
/// from what the game stored for each, by `tools/registry/bedrock-enchantments.mjs`).
pub fn enchantments() -> &'static [Enchantment] {
    static TABLE: OnceLock<Vec<Enchantment>> = OnceLock::new();
    TABLE.get_or_init(|| {
        ENCHANTMENTS
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let mut parts = l.split(' ');
                Some(Enchantment {
                    number: parts.next()?.parse().ok()?,
                    name: parts.next()?,
                    max_level: parts.next()?.parse().ok()?,
                })
            })
            .collect()
    })
}

/// The enchantment items store as `number`.
pub fn enchantment(number: i16) -> Option<Enchantment> {
    enchantments().iter().find(|e| e.number == number).copied()
}

/// The Java Edition's name of a Bedrock enchantment, such as
/// `minecraft:sharpness`; the curses are `binding_curse` and
/// `vanishing_curse` there.
pub fn java_enchantment(e: &Enchantment) -> String {
    let name = match e.name {
        "binding" => "binding_curse",
        "vanishing" => "vanishing_curse",
        n => n,
    };
    format!("minecraft:{name}")
}

/// Whether the game keeps two enchantments (by Bedrock's names) off one
/// item (`data/bedrock-<version>.enchantment-clashes.txt`, from the game's
/// own refusals, by `tools/registry/bedrock-items.mjs`).
pub fn enchantments_clash(a: &str, b: &str) -> bool {
    static TABLE: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            CLASHES.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(' ')).collect()
        })
        .iter()
        .any(|&(x, y)| (x == a && y == b) || (x == b && y == a))
}

/// The Bedrock enchantment of a Java name ([`java_enchantment`] the other way).
pub fn enchantment_of_java(java: &str) -> Option<Enchantment> {
    enchantments().iter().find(|e| java_enchantment(e) == java).copied()
}

/// An item stack Cubit can put in a Bedrock player's slot
/// (`data/bedrock-<version>.item-stacks.txt`, by
/// `tools/registry/bedrock-items.mjs`): the item as Bedrock names it, and
/// what the game says of it.
#[derive(Debug)]
pub struct Item {
    /// Such as `minecraft:bed`.
    pub id: &'static str,
    /// The stack's `Damage`: a bed's or a banner's colour, else 0.
    pub variant: i16,
    /// The Java item it is read and chosen as; `None` for one Java has not.
    pub java: Option<&'static str>,
    pub max_stack: u8,
    /// The wear it takes before it breaks; 0 for an item that does not wear.
    pub max_damage: u16,
    /// The enchantments the game puts on it, by Bedrock's names.
    pub enchantments: Vec<&'static str>,
    /// Its English name, for an item Java has not.
    pub name: Option<&'static str>,
    /// A new stack as the game stores it, without `Slot` and `Count`, in
    /// Cubit's notation ([`cubit_nbt::snbt`] reads it).
    pub stack: &'static str,
}

impl Item {
    /// The id the page shows it as: the Java item's, else its own.
    pub fn shown_id(&self) -> &'static str {
        self.java.unwrap_or(self.id)
    }
}

/// The recipes both games have (`data/bedrock-<version>.recipes.txt`, by
/// `tools/registry/bedrock-recipes.mjs`): Java's name, without `minecraft:`,
/// and Bedrock's of the same, several where Bedrock has one for each wood.
pub fn recipes() -> &'static [(&'static str, Vec<&'static str>)] {
    static TABLE: OnceLock<Vec<(&'static str, Vec<&'static str>)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let lines = RECIPES.lines().filter(|l| !l.starts_with('#'));
        lines
            .filter_map(|l| l.split_once('\t'))
            .map(|(java, bedrock)| (java, bedrock.split(' ').collect()))
            .collect()
    })
}

/// Every item stack Cubit can put in a Bedrock player's slot, by Bedrock id and variant.
pub fn items() -> &'static [Item] {
    const WRITTEN_BOOK: &str = "minecraft:written_book\t0\tminecraft:written_book\t16\t0\t-\t-\t{Damage: 0s, Name: \"minecraft:written_book\", WasPickedUp: 0b}";
    static TABLE: OnceLock<Vec<Item>> = OnceLock::new();
    TABLE.get_or_init(|| {
        ITEMS
            .lines()
            .chain([WRITTEN_BOOK])
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let [id, variant, java, max_stack, max_damage, enchantments, name, stack] = f.as_slice()
                else {
                    return None;
                };
                Some(Item {
                    id,
                    variant: variant.parse().ok()?,
                    java: Some(*java).filter(|j| *j != "-"),
                    max_stack: max_stack.parse().ok()?,
                    max_damage: max_damage.parse().ok()?,
                    enchantments: if *enchantments == "-" {
                        Vec::new()
                    } else {
                        enchantments.split(',').collect()
                    },
                    name: Some(*name).filter(|n| *n != "-"),
                    stack,
                })
            })
            .collect()
    })
}

/// The item a stored stack is: by its id, and by its variant where that
/// tells items apart (a bed's colour); any other variant (a potion's kind,
/// a tipped arrow's) is the item's own. `None` for an item the table lacks.
pub fn item(id: &str, variant: i64) -> Option<&'static Item> {
    let mut of_id = items().iter().filter(|i| i.id == id).peekable();
    let first = of_id.next()?;
    if of_id.peek().is_none() {
        return Some(first);
    }
    std::iter::once(first).chain(of_id).find(|i| i64::from(i.variant) == variant)
}

/// The item a page's id names: a Java item's, or one Java has not by its
/// Bedrock id. `None` for a Java item Bedrock has not (a debug stick).
pub fn item_of_shown(shown: &str) -> Option<&'static Item> {
    static TABLE: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let at = TABLE.get_or_init(|| items().iter().enumerate().map(|(n, i)| (i.shown_id(), n)).collect());
    at.get(shown).map(|&n| &items()[n])
}

/// An entity type of either edition (`data/bedrock-<version>.entity-types.txt`,
/// by `tools/registry/bedrock-entity-types.mjs`): the Java type, the Bedrock
/// identifier, and where several Java types are one Bedrock type, the
/// `Variant` that tells them apart (the wood of a boat).
#[derive(Debug)]
pub struct EntityType {
    pub java: Option<&'static str>,
    pub bedrock: Option<&'static str>,
    pub variant: Option<i32>,
    /// A new one of the type as the game stored it, in Cubit's notation;
    /// `None` where the game makes none on its own (a projectile).
    pub record: Option<&'static str>,
    /// A new young one as the game stored it; `None` for a type without young.
    pub young: Option<&'static str>,
}

/// Every entity type of either edition.
pub fn entity_types() -> &'static [EntityType] {
    static TABLE: OnceLock<Vec<EntityType>> = OnceLock::new();
    TABLE.get_or_init(|| {
        ENTITY_TYPES
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let f: Vec<&str> = l.splitn(5, '\t').collect();
                let [java, bedrock, variant, record, young] = f.as_slice() else { return None };
                let some = |v: &'static str| Some(v).filter(|v| *v != "-");
                Some(EntityType {
                    java: some(java),
                    bedrock: some(bedrock),
                    variant: some(variant).and_then(|v| v.parse().ok()),
                    record: some(record),
                    young: some(young),
                })
            })
            .collect()
    })
}

/// The type of a Java entity id.
pub fn entity_of_java(java: &str) -> Option<&'static EntityType> {
    entity_types().iter().find(|t| t.java == Some(java))
}

/// The type of a Bedrock identifier and its `Variant`: where the variant
/// tells Java types apart (a boat's wood), the one of that variant, else
/// the one of the identifier. Bedrock's first villagers (`villager`,
/// `zombie_villager`, before `_v2`) are Java's villagers.
pub fn entity_of_bedrock(identifier: &str, variant: Option<i64>) -> Option<&'static EntityType> {
    let identifier = match identifier {
        "minecraft:villager" => "minecraft:villager_v2",
        "minecraft:zombie_villager" => "minecraft:zombie_villager_v2",
        i => i,
    };
    let mut of = entity_types().iter().filter(|t| t.bedrock == Some(identifier)).peekable();
    let first = of.next()?;
    if of.peek().is_none() {
        return Some(first);
    }
    std::iter::once(first).chain(of).find(|t| t.variant.map(i64::from) == Some(variant.unwrap_or(0)))
}

/// A component group of a Bedrock entity that sets its variant, colour,
/// size or age (`data/bedrock-<version>.entity-groups.txt`, from the game's
/// entity definitions, by `tools/registry/bedrock-entity-groups.mjs`).
#[derive(Debug)]
pub struct EntityGroup {
    /// Such as `minecraft:cat`.
    pub identifier: &'static str,
    /// `variant`, `mark_variant`, `color`, `color2`, `skin_id`, `scale` or `is_baby`.
    pub component: &'static str,
    /// The value it sets (a scale's is a fraction); `None` for `is_baby`.
    pub value: Option<f64>,
    /// As `definitions` name it, without its `+`, such as `minecraft:cat_jellie`.
    pub group: &'static str,
}

fn entity_group_table() -> &'static [EntityGroup] {
    static TABLE: OnceLock<Vec<EntityGroup>> = OnceLock::new();
    TABLE.get_or_init(|| {
        ENTITY_GROUPS
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let mut f = l.split('\t');
                let (identifier, component, value, group) = (f.next()?, f.next()?, f.next()?, f.next()?);
                Some(EntityGroup { identifier, component, value: value.parse().ok(), group })
            })
            .collect()
    })
}

/// The groups of an entity type that set its variant, colour, size or age.
pub fn entity_groups(identifier: &str) -> impl Iterator<Item = &'static EntityGroup> + '_ {
    entity_group_table().iter().filter(move |g| g.identifier == identifier)
}

/// An enumerated property of a Bedrock entity type
/// (`data/bedrock-<version>.entity-properties.txt`, by
/// `tools/registry/bedrock-entity-groups.mjs`), kept in a record's
/// `properties`.
#[derive(Debug)]
pub struct EntityProperty {
    pub identifier: &'static str,
    /// Such as `minecraft:climate_variant`.
    pub name: &'static str,
    pub default: &'static str,
    pub values: Vec<&'static str>,
}

/// The enumerated property `name` of an entity type, if it has one.
pub fn entity_property(identifier: &str, name: &str) -> Option<&'static EntityProperty> {
    static TABLE: OnceLock<Vec<EntityProperty>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            ENTITY_PROPERTIES
                .lines()
                .filter(|l| !l.starts_with('#') && !l.is_empty())
                .filter_map(|l| {
                    let mut f = l.split('\t');
                    let (identifier, name, default, values) = (f.next()?, f.next()?, f.next()?, f.next()?);
                    Some(EntityProperty { identifier, name, default, values: values.split(',').collect() })
                })
                .collect()
        })
        .iter()
        .find(|p| p.identifier == identifier && p.name == name)
}

/// Who may ride an entity, and what families an entity is of: a line of
/// `data/bedrock-<version>.entity-seats.txt` (by
/// `tools/registry/bedrock-entity-groups.mjs`).
#[derive(Debug)]
struct SeatRow {
    seats: bool,
    identifier: &'static str,
    /// `None` for the entity's own component, else the group that has it.
    group: Option<&'static str>,
    count: u32,
    /// For `seats`, those that may sit (empty for any); else the families.
    families: Vec<&'static str>,
}

fn seat_rows() -> &'static [SeatRow] {
    static TABLE: OnceLock<Vec<SeatRow>> = OnceLock::new();
    TABLE.get_or_init(|| {
        ENTITY_SEATS
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let f: Vec<&'static str> = l.split('\t').collect();
                let group = Some(*f.get(2)?).filter(|g| *g != "-");
                Some(match *f.first()? {
                    "seats" => SeatRow {
                        seats: true,
                        identifier: f.get(1)?,
                        group,
                        count: f.get(3)?.parse().ok()?,
                        families: f
                            .get(4)
                            .filter(|v| **v != "*")
                            .map(|v| v.split(',').collect())
                            .unwrap_or_default(),
                    },
                    _ => SeatRow {
                        seats: false,
                        identifier: f.get(1)?,
                        group,
                        count: 0,
                        families: f.get(3)?.split(',').collect(),
                    },
                })
            })
            .collect()
    })
}

/// The row of a kind an entity has with the groups it has (its
/// `definitions` without their `+`): the last of its groups' in their
/// order that has one, else its own.
fn active_seat_row(identifier: &str, groups: &[&str], seats: bool) -> Option<&'static SeatRow> {
    let rows: Vec<&SeatRow> =
        seat_rows().iter().filter(|r| r.seats == seats && r.identifier == identifier).collect();
    groups
        .iter()
        .rev()
        .find_map(|g| rows.iter().find(|r| r.group == Some(g)).copied())
        .or_else(|| rows.iter().find(|r| r.group.is_none()).copied())
}

/// The seats of a Bedrock entity with the groups it has: how many, and the
/// families that may sit (empty for any); `None` where none may ride it.
pub fn entity_seats(identifier: &str, groups: &[&str]) -> Option<(u32, &'static [&'static str])> {
    active_seat_row(identifier, groups, true).map(|r| (r.count, r.families.as_slice()))
}

/// The families of a Bedrock entity with the groups it has.
pub fn entity_families(identifier: &str, groups: &[&str]) -> &'static [&'static str] {
    active_seat_row(identifier, groups, false).map_or(&[], |r| r.families.as_slice())
}

/// An event that puts a Bedrock entity in a state, as the game applies it
/// (`data/bedrock-<version>.entity-states.txt`, by
/// `tools/registry/bedrock-entity-states.mjs`).
#[derive(Debug)]
pub struct EntityEvent {
    /// Such as `minecraft:on_tame`.
    pub event: &'static str,
    /// The component groups it adds, and those it removes.
    pub add: Vec<&'static str>,
    pub remove: Vec<&'static str>,
    /// The values the game stored differently for one it was given, in
    /// Cubit's notation (a compound; `{}` for none).
    pub set: &'static str,
}

struct StateTables {
    records: HashMap<(&'static str, &'static str), &'static str>,
    events: HashMap<(&'static str, &'static str), EntityEvent>,
}

fn state_tables() -> &'static StateTables {
    static TABLES: OnceLock<StateTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut t = StateTables { records: HashMap::new(), events: HashMap::new() };
        let list = |s: &'static str| s.split(',').filter(|g| !g.is_empty()).collect::<Vec<_>>();
        for l in ENTITY_STATES.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let f: Vec<&'static str> = l.split('\t').collect();
            match f.as_slice() {
                ["record", id, state, record] => {
                    t.records.insert((*id, *state), *record);
                }
                ["event", id, state, event, add, remove, set] => {
                    t.events.insert(
                        (*id, *state),
                        EntityEvent { event, add: list(add), remove: list(remove), set },
                    );
                }
                _ => {}
            }
        }
        t
    })
}

/// The record the game stored for a new grown entity in a state, such as a
/// villager's `profession:farmer` or a slime's `size:2`.
pub fn entity_state_record(identifier: &str, state: &str) -> Option<&'static str> {
    state_tables().records.iter().find(|((i, s), _)| *i == identifier && *s == state).map(|(_, r)| *r)
}

/// The event that puts an entity of a type in a state (`tamed`, `saddled`,
/// `chested`), where the type has one.
pub fn entity_event(identifier: &str, state: &str) -> Option<&'static EntityEvent> {
    state_tables().events.iter().find(|((i, s), _)| *i == identifier && *s == state).map(|(_, e)| e)
}

/// The block entity of a Java block in both editions
/// (`data/bedrock-<version>.block-entities.txt`, by
/// `tools/registry/bedrock-block-entities.mjs`).
#[derive(Debug)]
pub struct BlockEntityKind {
    /// Such as `minecraft:oak_sign`.
    pub java_block: &'static str,
    /// Its block entity's id, such as `minecraft:sign`.
    pub java_id: &'static str,
    /// What the Java server's block entity held when the block was placed,
    /// without id and position, in Cubit's notation.
    pub java_default: &'static str,
    /// The record the Bedrock server made when the block was placed,
    /// without position; `None` where Bedrock keeps none. A block the
    /// server could not keep standing (a wall banner in the air) has the
    /// record of another block of the same Java block entity.
    pub bedrock: Option<&'static str>,
}

fn block_entity_table() -> &'static [BlockEntityKind] {
    static TABLE: OnceLock<Vec<BlockEntityKind>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut rows: Vec<BlockEntityKind> = BLOCK_ENTITIES
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let f: Vec<&'static str> = l.split('\t').collect();
                let [java_block, java_id, java_default, bedrock] = f.as_slice() else { return None };
                Some(BlockEntityKind {
                    java_block,
                    java_id,
                    java_default,
                    bedrock: Some(*bedrock).filter(|b| *b != "-"),
                })
            })
            .collect();
        let by_id: HashMap<&str, &str> = rows.iter().filter_map(|r| Some((r.java_id, r.bedrock?))).collect();
        for r in rows.iter_mut().filter(|r| r.bedrock.is_none()) {
            r.bedrock = by_id.get(r.java_id).copied();
        }
        rows
    })
}

/// The block entity of a Java block (its id, such as `minecraft:chest`).
pub fn block_entity_of_java(java_block: &str) -> Option<&'static BlockEntityKind> {
    block_entity_table().iter().find(|r| r.java_block == java_block)
}

/// A Bedrock game rule (`data/bedrock-<version>.rules.txt`, from what
/// the game lists, stores and calls it, by
/// `tools/registry/bedrock-game-rules.mjs`).
#[derive(Debug)]
pub struct GameRule {
    /// As `/gamerule` names it (`id`, such as `doDayLightCycle`), its kind,
    /// default and name; no group, as the game's settings have none.
    pub info: crate::RuleInfo,
    /// The key of `level.dat` it is kept under (such as `dodaylightcycle`);
    /// `None` for one the game does not keep there (`locatorbar`).
    pub key: Option<&'static str>,
    /// For a rule of words: each word and the number it is kept as.
    pub words: Vec<(&'static str, i64)>,
}

/// Every Bedrock game rule, in the order the game lists them.
pub fn game_rules() -> &'static [GameRule] {
    static TABLE: OnceLock<Vec<GameRule>> = OnceLock::new();
    TABLE.get_or_init(|| {
        GAME_RULES
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let mut f = l.split('\t');
                let (id, key, kind, default, name) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
                let (kind, words) = match kind {
                    "bool" => (crate::RuleKind::Bool, Vec::new()),
                    "int" => (crate::RuleKind::Int, Vec::new()),
                    k => {
                        let words = k
                            .strip_prefix("enum:")?
                            .split(',')
                            .filter_map(|w| w.split_once('='))
                            .filter_map(|(w, n)| Some((w, n.parse().ok()?)))
                            .collect();
                        (crate::RuleKind::Word, words)
                    }
                };
                Some(GameRule {
                    info: crate::RuleInfo { id, group: "", kind, default, name, description: "" },
                    key: Some(key).filter(|k| *k != "-"),
                    words,
                })
            })
            .collect()
    })
}

/// The Java biome a Bedrock biome number is read as.
pub fn java_biome(id: u32) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            BIOMES
                .lines()
                .filter_map(|l| l.split_once(' '))
                .filter_map(|(n, name)| Some((n.parse().ok()?, name)))
                .collect()
        })
        .get(&id)
        .copied()
}

/// The Bedrock biome number a Java biome is written as: the one read back
/// as that same biome. `None` for a Java biome Bedrock does not have (the
/// void, and the End's biomes but `minecraft:the_end`, as Bedrock's End has
/// one biome) and for biomes of data packs.
pub fn bedrock_biome(java: &str) -> Option<u32> {
    static TABLE: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            BIOMES
                .lines()
                .filter_map(|l| l.split_once(' '))
                .filter_map(|(n, name)| Some((name, n.parse().ok()?)))
                .collect()
        })
        .get(java)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn bedrock_states_read_as_java() {
        let log = java_state("minecraft:oak_log", &props(&[("pillar_axis", "x")])).unwrap();
        assert_eq!(log, "oak_log[axis=x]".parse().unwrap());
        // Bedrock's cobblestone stairs are named stone_stairs; property order does not count.
        let stairs = java_state(
            "minecraft:stone_stairs",
            &props(&[("weirdo_direction", "2"), ("upside_down_bit", "1"), ("minecraft:corner", "none")]),
        )
        .unwrap();
        assert_eq!(stairs.name, "minecraft:cobblestone_stairs");
        assert_eq!(stairs.property("half"), Some("top"));
        // A property this table does not know: the closest state of the block.
        let older = java_state(
            "minecraft:stone_stairs",
            &props(&[("weirdo_direction", "2"), ("upside_down_bit", "1")]),
        )
        .unwrap();
        assert_eq!(older.property("half"), Some("top"));
        assert_eq!(java_state("minecraft:air", &[]).unwrap().name, "minecraft:air");
        assert_eq!(java_state("minecraft:no_such_block", &[]), None);
        assert_eq!(java_biome(1), Some("minecraft:plains"));
        assert_eq!(java_biome(9), Some("minecraft:the_end"));
    }

    #[test]
    fn each_java_biome_bedrock_has_is_written_as_the_number_read_back_as_it() {
        let java = crate::biomes(JAVA_DATA_VERSION).names();
        let mut missing = Vec::new();
        for name in java {
            match bedrock_biome(name) {
                Some(id) => assert_eq!(java_biome(id), Some(*name)),
                None => missing.push(*name),
            }
        }
        missing.sort_unstable();
        assert_eq!(
            missing,
            [
                "minecraft:end_barrens",
                "minecraft:end_highlands",
                "minecraft:end_midlands",
                "minecraft:small_end_islands",
                "minecraft:the_void"
            ]
        );
        assert_eq!(bedrock_biome("minecraft:desert"), Some(2));
        assert_eq!(bedrock_biome("example:custom"), None);
    }

    /// Every state of every Java block, from the Java version's block table.
    fn every_java_state() -> Vec<BlockState> {
        let mut out = Vec::new();
        for (name, info) in crate::blocks(JAVA_DATA_VERSION) {
            let mut states = vec![Vec::<(String, String)>::new()];
            for (k, values) in &info.properties {
                states = states
                    .into_iter()
                    .flat_map(|s| {
                        values.iter().map(move |v| {
                            let mut s = s.clone();
                            s.push(((*k).to_owned(), (*v).to_owned()));
                            s
                        })
                    })
                    .collect();
            }
            out.extend(
                states.into_iter().map(|properties| BlockState { name: (*name).to_owned(), properties }),
            );
        }
        out
    }

    fn reads_as(b: &BedrockState) -> Option<BlockState> {
        let props: Vec<(String, String)> = b
            .properties
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    Value::Byte(n) => n.to_string(),
                    Value::Int(n) => n.to_string(),
                    Value::String(s) => (*s).to_owned(),
                };
                ((*k).to_owned(), v)
            })
            .collect();
        java_state(b.name, &props)
    }

    #[test]
    fn every_java_state_is_written_as_a_bedrock_state_that_reads_back() {
        let all = every_java_state();
        assert_eq!(all.len(), 37_840, "the Java block table and the mappings are of the same version");
        let mut same = 0;
        for java in &all {
            let b = bedrock_state(java).unwrap_or_else(|| panic!("{java} has no Bedrock state"));
            let back =
                reads_as(&b).unwrap_or_else(|| panic!("{java} is written as {b:?}, which does not read"));
            // A Bedrock state that stands for several Java states reads back as the one the block map names, of the same block.
            if back == *java {
                same += 1;
            } else {
                assert_eq!(
                    bedrock_state(&back).as_ref(),
                    Some(&b),
                    "{java} and {back} are not written alike"
                );
            }
        }
        assert_eq!(same, 18_896, "each Bedrock state reads back as exactly one Java state");
        // Commands keep back the end gateway and the double slabs of wool and concrete, but the game has them.
        let missing: std::collections::BTreeSet<&str> =
            all.iter().filter_map(bedrock_state).map(|b| b.name).filter(|n| !in_game(n)).collect();
        assert_eq!(missing.into_iter().collect::<Vec<_>>(), ["minecraft:moving_block", "minecraft:unknown"]);
        assert!(!has_block(&"minecraft:test_block".parse().unwrap()));
        assert!(has_block(&"minecraft:magenta_wool_slab[type=double]".parse().unwrap()));
    }

    /// As the game judged them (tools/registry/bedrock-heights.mjs), and as its own worlds store them.
    #[test]
    fn the_height_map_passes_over_what_light_goes_through() {
        for name in [
            "minecraft:air",
            "minecraft:short_grass",
            "minecraft:snow_layer",
            "minecraft:leaf_litter",
            "minecraft:glass",
            "minecraft:oak_stairs",
            "minecraft:wall_banner",
        ] {
            assert!(!counts_for_height(name), "{name} is passed over");
        }
        for name in [
            "minecraft:stone",
            "minecraft:grass_block",
            "minecraft:oak_leaves",
            "minecraft:water",
            "minecraft:no_such_block",
        ] {
            assert!(counts_for_height(name), "{name} counts");
        }
    }

    /// As the game placed them into water (tools/registry/bedrock-known.mjs).
    #[test]
    fn some_blocks_keep_the_water_they_are_placed_in() {
        for name in [
            "minecraft:skeleton_skull",
            "minecraft:chest",
            "minecraft:oak_leaves",
            "minecraft:oak_fence",
            "minecraft:kelp",
        ] {
            assert!(holds_water(name), "{name} holds water");
        }
        for name in ["minecraft:stone", "minecraft:dirt", "minecraft:torch", "minecraft:air"] {
            assert!(!holds_water(name), "{name} does not");
        }
    }

    #[test]
    fn bedrock_values_have_the_kinds_the_game_stores() {
        let log = bedrock_state(&"minecraft:oak_log[axis=x]".parse().unwrap()).unwrap();
        assert_eq!(
            log,
            BedrockState { name: "minecraft:oak_log", properties: vec![("pillar_axis", Value::String("x"))] }
        );
        let button =
            bedrock_state(&"minecraft:acacia_button[face=floor,facing=north,powered=true]".parse().unwrap())
                .unwrap();
        assert_eq!(
            button.properties,
            vec![("button_pressed_bit", Value::Byte(1)), ("facing_direction", Value::Int(1))]
        );
        // Bedrock 1.26 stores a fence's connections too, under names of their own.
        let fence = bedrock_state(
            &"minecraft:oak_fence[east=true,north=false,south=true,waterlogged=false,west=false]"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            fence.properties,
            [
                ("minecraft:connection_east", Value::Byte(1)),
                ("minecraft:connection_north", Value::Byte(0)),
                ("minecraft:connection_south", Value::Byte(1)),
                ("minecraft:connection_west", Value::Byte(0))
            ]
        );
        // Water is not part of a Bedrock state (it is the second layer's block): wet and dry are written alike.
        let dry = bedrock_state(
            &"minecraft:oak_fence[east=true,north=false,south=true,waterlogged=false,west=false]"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(fence, dry);
        // A banner's colour is in its block entity: every colour is written as the white banner.
        let black = bedrock_state(&"minecraft:black_banner[rotation=4]".parse().unwrap()).unwrap();
        assert_eq!(black, bedrock_state(&"minecraft:white_banner[rotation=4]".parse().unwrap()).unwrap());
        assert_eq!(bedrock_state(&"minecraft:no_such_block".parse().unwrap()), None);
    }

    #[test]
    fn a_lever_that_is_on_stays_on() {
        for (face, facing) in ["floor", "ceiling", "wall"]
            .iter()
            .flat_map(|f| ["north", "south", "east", "west"].map(|d| (*f, d)))
        {
            for on in [false, true] {
                let java = format!("minecraft:lever[face={face},facing={facing},powered={on}]");
                let b = bedrock_state(&java.parse().unwrap()).unwrap();
                assert!(b.properties.contains(&("open_bit", Value::Byte(i8::from(on)))), "{java}");
                let text = b.properties.iter().map(|(k, v)| {
                    let v = match v {
                        Value::Byte(n) => n.to_string(),
                        Value::Int(n) => n.to_string(),
                        Value::String(s) => (*s).to_owned(),
                    };
                    ((*k).to_owned(), v)
                });
                let back = java_state(b.name, &text.collect::<Vec<_>>()).unwrap();
                assert_eq!(back.property("powered"), Some(if on { "true" } else { "false" }), "{java}");
            }
        }
    }

    #[test]
    fn items_are_read_as_java_items_and_back() {
        assert!(items().len() > 1600, "{} items", items().len());
        // A bed's colour is its variant; a potion's kind is not a different item.
        let red = item("minecraft:bed", 14).unwrap();
        assert_eq!((red.java, red.max_stack), (Some("minecraft:red_bed"), 1));
        assert_eq!(
            item_of_shown("minecraft:red_bed").map(|i| (i.id, i.variant)),
            Some(("minecraft:bed", 14))
        );
        assert_eq!(item("minecraft:potion", 21).and_then(|i| i.java), Some("minecraft:potion"));
        // Java items Bedrock has not, and Bedrock items Java has not.
        assert!(item_of_shown("minecraft:debug_stick").is_none());
        assert_eq!(item_of_shown("minecraft:stick").map(|i| i.id), Some("minecraft:stick"));
        let light = item_of_shown("minecraft:light_block_7").unwrap();
        assert_eq!((light.java, light.name), (None, Some("Light 7")));
        // Different ids: Java's nether bricks are Bedrock's nether_brick, Java's nether brick its netherbrick.
        assert_eq!(item_of_shown("minecraft:nether_bricks").map(|i| i.id), Some("minecraft:nether_brick"));
        assert_eq!(item("minecraft:nether_brick", 0).and_then(|i| i.java), Some("minecraft:nether_bricks"));
        let sword = item_of_shown("minecraft:diamond_sword").unwrap();
        assert_eq!(sword.max_damage, 1561);
        assert!(sword.enchantments.contains(&"sharpness") && !sword.enchantments.contains(&"protection"));
        assert!(cubit_nbt::snbt::parse(item_of_shown("minecraft:oak_log").unwrap().stack).is_ok());
        assert!(enchantments_clash("smite", "sharpness") && !enchantments_clash("sharpness", "unbreaking"));
        assert_eq!(enchantment_of_java("minecraft:vanishing_curse").map(|e| e.name), Some("vanishing"));
    }
}
