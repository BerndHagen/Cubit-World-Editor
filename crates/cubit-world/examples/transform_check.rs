//! Compares Cubit's block state transforms with the game's own, as
//! `tools/registry/transforms.mjs` dumps them: one line per state with the
//! game's results for a clockwise quarter turn, a half turn, a
//! counterclockwise quarter turn, a north-south and an east-west mirror.
//!
//!   cargo run --release -p cubit-world --example transform_check <table>
//!
//! Every difference must be one of the deliberate ones the transform module
//! documents; any other fails the check.

use cubit_chunk::BlockState;
use cubit_world::transform::{Mirror, Rotation, Transform};

/// `Block{minecraft:oak_stairs}[facing=north,half=top]` as a state.
fn parse(text: &str) -> BlockState {
    let id = text.trim_start_matches("Block{").split('}').next().unwrap_or_default();
    let props = text.split_once('[').map(|(_, p)| p.trim_end_matches(']')).unwrap_or("");
    let mut state = BlockState::new(id);
    for kv in props.split(',').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        state.properties.push((k.to_owned(), v.to_owned()));
    }
    state
}

/// Why Cubit differs from the game for this block and transform, if it may.
fn deliberate(
    id: &str,
    mirror: bool,
    game: &BlockState,
    ours: &BlockState,
    original: &BlockState,
) -> Option<&'static str> {
    let changed: Vec<&str> = ours
        .properties
        .iter()
        .filter(|(k, v)| game.property(k) != Some(v))
        .map(|(k, _)| k.as_str())
        .collect();
    let short = id.trim_start_matches("minecraft:");
    if matches!(short, "fire" | "chorus_plant") {
        return Some("the game leaves fire's and chorus plants' sides unturned");
    }
    if mirror && short.ends_with("anvil") && changed == ["facing"] {
        return Some("the game does not mirror anvils");
    }
    if mirror && short.ends_with("_stairs") && changed.iter().all(|k| *k == "shape" || *k == "facing") {
        return Some("the game keeps the corner hand of stairs mirrored across their facing");
    }
    if mirror && short.ends_with("chest") && changed == ["type"] {
        return Some("the game keeps each half's type when it mirrors a double chest");
    }
    // Fixed in the game since: older versions turned these wrongly.
    if game == original
        && matches!(short, "bee_nest" | "beehive" | "bell" | "chiseled_bookshelf" | "decorated_pot")
    {
        return Some(
            "before 1.20 the game did not turn bee nests, beehives, bells, chiseled bookshelves and decorated pots",
        );
    }
    if game == original && mirror && short == "jigsaw" {
        return Some("in 1.14 the game did not mirror jigsaws");
    }
    if short.ends_with("rail") && changed == ["shape"] && !mirror {
        return Some("before 1.20 the game turned straight rails a quarter for a half turn");
    }
    None
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: transform_check <table>");
    let text = std::fs::read_to_string(&path).expect("read the table");
    let transforms = [
        (Transform::new(Rotation::Clockwise90, Mirror::None), false),
        (Transform::new(Rotation::Clockwise180, Mirror::None), false),
        (Transform::new(Rotation::Counterclockwise90, Mirror::None), false),
        (Transform::new(Rotation::None, Mirror::NorthSouth), true),
        (Transform::new(Rotation::None, Mirror::EastWest), true),
    ];
    let (mut states, mut equal) = (0usize, 0usize);
    let mut allowed: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let mut wrong = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let original = parse(cols[0]);
        states += 1;
        for ((t, mirror), game) in transforms.iter().zip(&cols[1..]) {
            let game = parse(game);
            let ours = t.state(&original);
            let same = ours.name == game.name
                && ours.properties.len() == game.properties.len()
                && ours.properties.iter().all(|(k, v)| game.property(k) == Some(v));
            if same {
                equal += 1;
            } else if let Some(why) = deliberate(&original.name, *mirror, &game, &ours, &original) {
                *allowed.entry(why).or_default() += 1;
            } else {
                wrong.push(format!("{original} {t:?}: game {game}, Cubit {ours}"));
            }
        }
    }
    println!("{states} states, {} transforms: {equal} as the game does", states * transforms.len());
    for (why, n) in &allowed {
        println!("  {n:>5} deliberately different: {why}");
    }
    for w in wrong.iter().take(20) {
        println!("WRONG {w}");
    }
    if !wrong.is_empty() {
        println!("{} wrong", wrong.len());
        std::process::exit(1);
    }
}
