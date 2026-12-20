//! Raw data: every tag of the world's data files, to see and change as it
//! is stored. The files are those [`crate::data_files`] lists (`level.dat`,
//! the player files and the saved data of the world and each dimension),
//! without `level.dat_old`, the game's own backup.
//!
//! A tag is named by its path from the file's root: compound keys and list
//! or array indices. Paths name tags as the file has them when read, so
//! several changes to one file can be waiting together: values are set and
//! tags added first, appended list items next, and tags taken out last,
//! deepest first and later items before earlier ones, so no change moves a
//! tag another change names. Raw changes are written before the changes
//! of Cubit's pages in the same save.
//!
//! Tags Cubit's pages edit are named for them ([`Known`]); their values are
//! changed on those pages, not here, so one value has one place to change.

#[cfg(test)]
use cubit_nbt::Compound;
use cubit_nbt::snbt::{kind_name, to_snbt};
use cubit_nbt::{Inner, Tag, TagKind};

use crate::Result;
use crate::world_data::{Files, data_error};

/// Arrays longer than this are summed up, not listed, and not edited here.
pub const ARRAY_SHOWN: usize = 1024;

/// One tag of a file, with the tags in it.
#[derive(Clone, Debug, PartialEq)]
pub struct RawNode {
    /// Its key in a compound, or its index in a list or array; empty for the root.
    pub name: String,
    pub kind: TagKind,
    /// The value in the game's notation for numbers, text and arrays up to
    /// [`ARRAY_SHOWN`] items; none for compounds, lists and longer arrays.
    pub value: Option<String>,
    /// How many tags a compound or list holds, or items an array.
    pub len: usize,
    pub children: Vec<RawNode>,
    /// What Cubit's pages call it, when they edit it.
    pub known: Option<Known>,
}

/// A tag one of Cubit's pages edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// A world setting on the General page, such as `difficulty`.
    Setting(&'static str),
    /// A game rule, by its id.
    Rule(String),
    /// A player's value on their page, such as `health`.
    Player(&'static str),
    /// A player's items, which their page shows: `Inventory`, `EnderItems`, `equipment`.
    Items,
    /// A player's respawn point, on their page.
    Respawn,
    /// In a chunk: a tag that stays as it is.
    Fixed,
    /// In a Bedrock chunk: what the game keeps for itself, with all in it.
    Own,
    /// In a chunk: a section's packed blocks.
    Blocks,
    /// In a chunk: a section's packed biomes.
    Biomes,
}

impl Known {
    /// As the app names it: `setting:difficulty`, `rule:keepInventory`, `player:health`, `items`, `respawn`, `fixed`, `own`, `blocks`, `biomes`.
    pub fn code(&self) -> String {
        match self {
            Self::Setting(k) => format!("setting:{k}"),
            Self::Rule(id) => format!("rule:{id}"),
            Self::Player(k) => format!("player:{k}"),
            Self::Items => "items".to_owned(),
            Self::Respawn => "respawn".to_owned(),
            Self::Fixed => "fixed".to_owned(),
            Self::Own => "own".to_owned(),
            Self::Blocks => "blocks".to_owned(),
            Self::Biomes => "biomes".to_owned(),
        }
    }

    /// True for a single value a page edits: shown here, changed there.
    pub fn is_value(&self) -> bool {
        matches!(self, Self::Setting(_) | Self::Rule(_) | Self::Player(_))
    }
}

/// A data file of the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawFile {
    /// Relative to the world folder, with `/`.
    pub file: String,
    pub bytes: u64,
}

/// The world's data files Raw data shows, in the order of [`crate::data_files`].
pub fn raw_files(world: &std::path::Path) -> Result<Vec<RawFile>> {
    Ok(crate::data_files(world)?
        .into_iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(world).ok()?.to_string_lossy().replace('\\', "/");
            (rel != "level.dat_old")
                .then(|| RawFile { bytes: p.metadata().map_or(0, |m| m.len()), file: rel })
        })
        .collect())
}

fn check_file(world: &std::path::Path, file: &str) -> Result<()> {
    if raw_files(world)?.iter().any(|f| f.file == file) {
        Ok(())
    } else {
        Err(data_error(format!("{file} is not one of the world's data files")))
    }
}

/// Reads a data file as a tree of its tags.
pub fn read_raw(world: &std::path::Path, file: &str) -> Result<RawNode> {
    check_file(world, file)?;
    let mut files = Files::new(world);
    let doc = files.doc(file)?.ok_or_else(|| data_error(format!("{file} is not there")))?;
    let mut path = Vec::new();
    Ok(node(file, &mut path, String::new(), &doc.tag))
}

fn node(file: &str, path: &mut Vec<String>, name: String, tag: &Tag) -> RawNode {
    let known = known(file, path);
    let (value, len, children) = match tag {
        Tag::Compound(c) => {
            let children = c
                .iter()
                .map(|(k, v)| {
                    let k = k.to_string_lossy().into_owned();
                    path.push(k.clone());
                    let n = node(file, path, k, v);
                    path.pop();
                    n
                })
                .collect();
            (None, c.len(), children)
        }
        Tag::List(l) => {
            let children = l
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    path.push(i.to_string());
                    let n = node(file, path, i.to_string(), v);
                    path.pop();
                    n
                })
                .collect();
            (None, l.len(), children)
        }
        Tag::ByteArray(v) => (shown_array(tag, v.len()), v.len(), Vec::new()),
        Tag::IntArray(v) => (shown_array(tag, v.len()), v.len(), Vec::new()),
        Tag::LongArray(v) => (shown_array(tag, v.len()), v.len(), Vec::new()),
        other => (Some(to_snbt(other)), 0, Vec::new()),
    };
    RawNode { name, kind: tag.kind(), value, len, children, known }
}

fn shown_array(tag: &Tag, len: usize) -> Option<String> {
    (len <= ARRAY_SHOWN).then(|| to_snbt(tag))
}

/// What Cubit's pages call the tag at `path` of `file`, if they edit it.
fn known(file: &str, path: &[String]) -> Option<Known> {
    let is = |p: &[String], q: &[&str]| p.len() == q.len() && p.iter().zip(q).all(|(a, b)| a == b);
    for (key, place_file, place_path) in crate::world_data::setting_places() {
        if place_file == file && path == place_path.as_slice() {
            return Some(Known::Setting(key));
        }
    }
    for (rules_file, rules_path) in crate::world_data::rule_places() {
        if rules_file == file
            && path.len() == rules_path.len() + 1
            && is(&path[..rules_path.len()], rules_path)
        {
            return Some(Known::Rule(path[rules_path.len()].clone()));
        }
    }
    // The player's compound: the host's in level.dat before 26.1, else the file's root.
    let player = if file == "level.dat" {
        path.strip_prefix(&["Data".to_owned(), "Player".to_owned()][..])?
    } else if file.starts_with("playerdata/") || file.starts_with("players/data/") {
        path
    } else {
        return None;
    };
    for (key, place) in crate::player_data::value_places() {
        if player == place.as_slice() {
            return Some(Known::Player(key));
        }
    }
    match player.first().map(String::as_str) {
        Some("Inventory" | "EnderItems" | "equipment") if player.len() == 1 => Some(Known::Items),
        Some("respawn") if player.len() == 1 => Some(Known::Respawn),
        Some("SpawnX" | "SpawnY" | "SpawnZ" | "SpawnForced" | "SpawnDimension" | "SpawnAngle")
            if player.len() == 1 =>
        {
            Some(Known::Respawn)
        }
        _ => None,
    }
}

/// A change to a data file's tags; paths name tags as the file has them when read.
#[derive(Clone, Debug, PartialEq)]
pub enum RawEdit {
    /// Gives the tag at `path` a new value. A compound's entry may change
    /// its kind; a list's item keeps the list's kind; the root stays a compound.
    Set { file: String, path: Vec<String>, value: Tag },
    /// Puts a new tag into the compound or list at `path`: under `key` in a
    /// compound, which must not have it, or at the end of a list (`key` none).
    Add { file: String, path: Vec<String>, key: Option<String>, value: Tag },
    /// Takes the tag at `path` out of its compound or list.
    Remove { file: String, path: Vec<String> },
}

impl RawEdit {
    pub fn file(&self) -> &str {
        match self {
            Self::Set { file, .. } | Self::Add { file, .. } | Self::Remove { file, .. } => file,
        }
    }

    pub(crate) fn path(&self) -> &[String] {
        match self {
            Self::Set { path, .. } | Self::Add { path, .. } | Self::Remove { path, .. } => path,
        }
    }

    /// The order of application: sets and compound additions, then list
    /// appends, then removals.
    fn stage(&self) -> u8 {
        match self {
            Self::Set { .. } | Self::Add { key: Some(_), .. } => 0,
            Self::Add { key: None, .. } => 1,
            Self::Remove { .. } => 2,
        }
    }
}

/// The contents of the tag at `path` under `root`, which must hold others.
fn inside<'t>(root: &'t mut Tag, path: &[String]) -> Result<Inner<'t>> {
    let missing = |depth: usize| data_error(format!("{} is not there", path[..depth].join(" > ")));
    let mut here = Inner::of(root).ok_or_else(|| data_error("the file's root holds no tags"))?;
    for (depth, part) in path.iter().enumerate() {
        here = match here {
            Inner::Compound(c) => Inner::of(c.get_mut(part).ok_or_else(|| missing(depth + 1))?),
            Inner::List(l) => {
                let i: usize = part.parse().map_err(|_| missing(depth + 1))?;
                l.get_mut(i).ok_or_else(|| missing(depth + 1))?.into_inner()
            }
            _ => None,
        }
        .ok_or_else(|| data_error(format!("{} holds no tags", path[..=depth].join(" > "))))?;
    }
    Ok(here)
}

/// Applies `edits` to the files, in the order the module describes.
pub(crate) fn apply_raw(files: &mut Files<'_>, edits: &[&RawEdit]) -> Result<()> {
    let world = files.world().to_path_buf();
    for e in edits {
        check_file(&world, e.file())?;
        if e.path().iter().any(String::is_empty) && !matches!(e, RawEdit::Add { .. }) {
            return Err(data_error("a path names each tag"));
        }
    }
    let mut ordered: Vec<&RawEdit> = edits.to_vec();
    // Stable: sets and additions keep the order they were made in; removals go deepest and last first.
    ordered.sort_by(|a, b| {
        a.stage().cmp(&b.stage()).then_with(|| {
            if a.stage() == 2 && b.stage() == 2 {
                removal_order(b.path(), a.path())
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    for e in ordered {
        let doc = files.doc(e.file())?.ok_or_else(|| data_error(format!("{} is not there", e.file())))?;
        apply_one(&mut doc.tag, e)?;
    }
    Ok(())
}

/// Applies one edit to a document's root tag.
fn apply_one(root: &mut Tag, e: &RawEdit) -> Result<()> {
    match e {
        RawEdit::Set { path, value, .. } => {
            let Some((last, parent)) = path.split_last() else {
                if !matches!(value, Tag::Compound(_)) {
                    return Err(data_error("a file's root is a compound"));
                }
                *root = value.clone();
                return Ok(());
            };
            let missing = || data_error(format!("{} is not there", path.join(" > ")));
            match inside(root, parent)? {
                Inner::Compound(c) => {
                    if !c.contains_key(last) {
                        return Err(missing());
                    }
                    c.insert(last.as_str(), value.clone());
                }
                Inner::List(l) => {
                    let i: usize = last.parse().map_err(|_| missing())?;
                    let kind = l.kind();
                    let mut item = l.get_mut(i).ok_or_else(missing)?;
                    item.set(value.clone()).map_err(|_| {
                        data_error(format!(
                            "a list of {} holds no {}",
                            kind_name(kind),
                            kind_name(value.kind())
                        ))
                    })?;
                }
                Inner::Bytes(v) => set_element(v, last, value, path)?,
                Inner::Ints(v) => set_element(v, last, value, path)?,
                Inner::Longs(v) => set_element(v, last, value, path)?,
            }
        }
        RawEdit::Add { path, key, value, .. } => match (inside(root, path)?, key) {
            (Inner::Compound(c), Some(k)) => {
                if k.is_empty() {
                    return Err(data_error("a new tag has a name"));
                }
                if c.contains_key(k) {
                    return Err(data_error(format!("{k} is there already")));
                }
                c.insert(k.as_str(), value.clone());
            }
            (Inner::List(l), None) => {
                let kind = l.kind();
                l.push(value.clone()).map_err(|_| {
                    data_error(format!("a list of {} holds no {}", kind_name(kind), kind_name(value.kind())))
                })?;
            }
            (Inner::Compound(_), None) => return Err(data_error("a new tag in a compound has a name")),
            (Inner::List(_), Some(_)) => return Err(data_error("a list's items have no names")),
            _ => return Err(data_error("an array's items are changed, not added, here")),
        },
        RawEdit::Remove { path, .. } => {
            let (last, parent) = path.split_last().ok_or_else(|| data_error("a file's root stays"))?;
            let gone = || data_error(format!("{} is not there", path.join(" > ")));
            match inside(root, parent)? {
                Inner::Compound(c) => {
                    c.remove(last).ok_or_else(gone)?;
                }
                Inner::List(l) => {
                    let i: usize = last.parse().map_err(|_| gone())?;
                    if i >= l.len() {
                        return Err(gone());
                    }
                    let mut n = 0;
                    l.retain(|_| {
                        n += 1;
                        n - 1 != i
                    });
                }
                _ => return Err(data_error("an array's items are changed, not taken out, here")),
            }
        }
    }
    Ok(())
}

/// Applies `edits` to one compound, such as a block entity's or an
/// entity's data, in the order [`apply_raw`] applies a file's (their
/// `file` is not looked at): paths start at the compound.
pub fn apply_raw_to(root: &mut Tag, edits: &[RawEdit]) -> Result<()> {
    if edits.iter().any(|e| e.path().iter().any(String::is_empty) && !matches!(e, RawEdit::Add { .. })) {
        return Err(data_error("a path names each tag"));
    }
    let mut ordered: Vec<&RawEdit> = edits.iter().collect();
    ordered.sort_by(|a, b| {
        a.stage().cmp(&b.stage()).then_with(|| {
            if a.stage() == 2 && b.stage() == 2 {
                removal_order(b.path(), a.path())
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    for e in ordered {
        apply_one(root, e)?;
    }
    Ok(())
}

/// A compound as a tree of its tags, as [`read_raw`] gives a file's: for
/// one object's data, which no page knows the tags of.
pub fn raw_tree(tag: &Tag) -> RawNode {
    node("", &mut Vec::new(), String::new(), tag)
}

/// Removals deeper first, and in one list later items first.
fn removal_order(a: &[String], b: &[String]) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| {
        let index = |p: &[String]| p.last().and_then(|s| s.parse::<usize>().ok());
        match (index(a), index(b)) {
            (Some(x), Some(y)) if a[..a.len() - 1] == b[..b.len() - 1] => x.cmp(&y),
            _ => std::cmp::Ordering::Equal,
        }
    })
}

fn set_element<T: TryFrom<i64>>(v: &mut [T], last: &str, value: &Tag, path: &[String]) -> Result<()> {
    let i: usize = last.parse().map_err(|_| data_error(format!("{last} is not an item")))?;
    let slot = v.get_mut(i).ok_or_else(|| data_error(format!("{} is not there", path.join(" > "))))?;
    let n = value
        .as_i64()
        .filter(|_| !matches!(value, Tag::Float(_) | Tag::Double(_)))
        .ok_or_else(|| data_error("an array holds whole numbers"))?;
    *slot = T::try_from(n).map_err(|_| data_error(format!("{n} does not fit this array")))?;
    Ok(())
}

/// The tag of a compound's root; for checks in tests.
#[cfg(test)]
fn root(files: &mut Files<'_>, file: &str) -> Compound {
    files.doc(file).unwrap().unwrap().tag.as_compound().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_data::{DataEdit, world_data_changes};
    use cubit_nbt::snbt::parse;
    use cubit_nbt::{Flavor, NamedTag};

    fn world(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cubit-raw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let level = parse(r#"{Data: {DataVersion: 4671, Difficulty: 2b, LevelName: "W", GameRules: {keepInventory: "false"}, Player: {Health: 20.0f, Pos: [1.0d, 64.0d, 2.0d], Inventory: []}, Custom: {a: 1, b: [1, 2, 3, 4]}, Arr: [I; 5, 6]}}"#).unwrap();
        std::fs::write(
            dir.join("level.dat"),
            cubit_nbt::to_vec(&NamedTag::new(level), Flavor::Java).unwrap(),
        )
        .unwrap();
        let raids = parse("{data: {Raids: [], NextAvailableID: 1}, DataVersion: 4671}").unwrap();
        std::fs::write(
            dir.join("data/raids.dat"),
            cubit_nbt::to_vec(&NamedTag::new(raids), Flavor::Java).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("level.dat_old"), b"").unwrap();
        dir
    }

    fn p(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn lists_and_reads_the_files_naming_what_the_pages_edit() {
        let w = world("read");
        let files: Vec<String> = raw_files(&w).unwrap().into_iter().map(|f| f.file).collect();
        assert_eq!(files, ["level.dat", "data/raids.dat"], "the game's backup left out");
        let tree = read_raw(&w, "level.dat").unwrap();
        let data = &tree.children[0];
        let find = |name: &str| data.children.iter().find(|c| c.name == name).unwrap();
        assert_eq!(find("Difficulty").known, Some(Known::Setting("difficulty")));
        assert_eq!(find("Difficulty").value.as_deref(), Some("2b"));
        assert_eq!(find("GameRules").children[0].known, Some(Known::Rule("keepInventory".into())));
        let player = find("Player");
        assert_eq!(player.children[0].known, Some(Known::Player("health")));
        assert_eq!(player.children[1].children[1].known, Some(Known::Player("pos_y")), "an element of Pos");
        assert_eq!(player.children[2].known, Some(Known::Items));
        assert_eq!(find("Custom").known, None);
        assert_eq!(find("Arr").value.as_deref(), Some("[I; 5, 6]"));
        assert!(read_raw(&w, "level.dat_old").is_err());
        assert!(read_raw(&w, "../x.dat").is_err());
        std::fs::remove_dir_all(w).unwrap();
    }

    #[test]
    fn changes_name_tags_as_the_file_has_them() {
        let w = world("edit");
        let raw = |e: RawEdit| DataEdit::Raw(e);
        let file = || "level.dat".to_owned();
        let edits = [
            // Taking out item 1 of the list, then changing item 3: item 3 as the file has it.
            raw(RawEdit::Remove { file: file(), path: p(&["Data", "Custom", "b", "1"]) }),
            raw(RawEdit::Set { file: file(), path: p(&["Data", "Custom", "b", "3"]), value: Tag::Int(40) }),
            raw(RawEdit::Remove { file: file(), path: p(&["Data", "Custom", "b", "0"]) }),
            raw(RawEdit::Add {
                file: file(),
                path: p(&["Data", "Custom", "b"]),
                key: None,
                value: Tag::Int(50),
            }),
            raw(RawEdit::Set {
                file: file(),
                path: p(&["Data", "Custom", "a"]),
                value: Tag::String("now text".into()),
            }),
            raw(RawEdit::Add {
                file: file(),
                path: p(&["Data", "Custom"]),
                key: Some("c".into()),
                value: parse("{x: 1b}").unwrap(),
            }),
            raw(RawEdit::Set { file: file(), path: p(&["Data", "Arr", "1"]), value: Tag::Int(7) }),
            raw(RawEdit::Set {
                file: "data/raids.dat".into(),
                path: p(&["data", "NextAvailableID"]),
                value: Tag::Int(9),
            }),
            // A page's change in the same save: written after the raw ones.
            DataEdit::Setting { key: "name".into(), value: crate::world_data::Value::Text("Renamed".into()) },
        ];
        let changes = world_data_changes(&w, &edits).unwrap();
        assert_eq!(changes.len(), 2, "each file written once");
        let mut files = Files::new(&w);
        // Read what the changes would write.
        for c in &changes {
            let Some(cubit_session::Contents::Bytes(bytes)) = &c.contents else { panic!("a write") };
            let name = if c.path.contains("raids") { "data/raids.dat" } else { "level.dat" };
            std::fs::write(w.join(name), bytes).unwrap();
        }
        let level = root(&mut files, "level.dat");
        let data = level.get_compound("Data").unwrap();
        assert_eq!(
            to_snbt(&Tag::Compound(data.get_compound("Custom").unwrap().clone())),
            r#"{a: "now text", b: [3, 40, 50], c: {x: 1b}}"#
        );
        assert_eq!(to_snbt(data.get("Arr").unwrap()), "[I; 5, 7]");
        assert_eq!(data.get_str("LevelName"), Some("Renamed"));
        assert_eq!(
            root(&mut files, "data/raids.dat").get_compound("data").unwrap().get_i64("NextAvailableID"),
            Some(9)
        );
        std::fs::remove_dir_all(w).unwrap();
    }

    #[test]
    fn refuses_what_would_not_fit() {
        let w = world("refuse");
        let try_edit = |e: RawEdit| world_data_changes(&w, &[DataEdit::Raw(e)]);
        let f = || "level.dat".to_owned();
        assert!(
            try_edit(RawEdit::Set { file: f(), path: p(&["Data", "Nope"]), value: Tag::Int(1) }).is_err()
        );
        assert!(
            try_edit(RawEdit::Set { file: f(), path: p(&["Data", "Custom", "b", "0"]), value: Tag::Byte(1) })
                .is_err(),
            "a list of ints"
        );
        assert!(
            try_edit(RawEdit::Set { file: f(), path: p(&["Data", "Arr", "0"]), value: Tag::Long(1 << 40) })
                .is_err()
        );
        assert!(
            try_edit(RawEdit::Add {
                file: f(),
                path: p(&["Data", "Custom"]),
                key: Some("a".into()),
                value: Tag::Int(1)
            })
            .is_err(),
            "there already"
        );
        assert!(
            try_edit(RawEdit::Add { file: f(), path: p(&["Data", "Custom"]), key: None, value: Tag::Int(1) })
                .is_err()
        );
        assert!(try_edit(RawEdit::Remove { file: f(), path: vec![] }).is_err());
        assert!(
            try_edit(RawEdit::Set { file: "level.dat_old".into(), path: p(&["Data"]), value: Tag::Int(1) })
                .is_err()
        );
        assert!(
            try_edit(RawEdit::Set { file: f(), path: vec![], value: Tag::Int(1) }).is_err(),
            "the root is a compound"
        );
        std::fs::remove_dir_all(w).unwrap();
    }
}
