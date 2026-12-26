//! The scoreboard of a converted world.
//!
//! An older Java version keeps it whole, in its own form and names: what
//! an objective counts is named as that version names it, and one that
//! counts something it does not have keeps its scores and counts no more.
//!
//! Bedrock's has objectives, the scores of players, entities and made-up
//! names, and where they are shown. It counts nothing by itself and has no
//! teams, so an objective that counted deaths keeps the numbers it had. In
//! Java a player's scores go by their name and an entity's by its UUID; in
//! Bedrock both go by the id the game gave them.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_bedrock::text::{PLAIN, bedrock_text};
use cubit_nbt::{Compound, Flavor, NamedTag, Tag};

use super::progress::Names;
use super::{Target, bedrock_error, compound_list, error, list, write_gz};
use crate::layout::DIMENSIONS_FOLDER;
use crate::players::{format_uuid, parse_uuid, read_compound};
use crate::{Error, Result};

const BEDROCK_KEY: &str = "scoreboard";
/// The first data version of 1.13, whose scoreboard's texts are components.
const V1_13: i32 = 1519;
/// The first data version of 1.18, which takes names of any length.
const V1_18: i32 = 2860;
/// The first data version of 1.20.2, which names the places of display.
const V1_20_2: i32 = 3578;
/// The first data version of 1.20.3, whose numbers can be shown in other ways.
const V1_20_3: i32 = 3698;
/// The longest name of an objective before 1.18.
const LONGEST: usize = 16;

/// Teams' colours by the number their sidebar had before 1.20.2.
const COLOURS: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// Where a scoreboard was shown, by number, before 1.20.2 (`slot_1`).
fn place_number(name: &str) -> Option<usize> {
    match name {
        "list" => Some(0),
        "sidebar" => Some(1),
        "below_name" => Some(2),
        _ => {
            let colour = name.strip_prefix("sidebar.team.")?;
            COLOURS.iter().position(|c| *c == colour).map(|n| n + 3)
        }
    }
}

/// A place of display by the name it has since 1.20.2.
fn place_name(stored: &str) -> Option<String> {
    let Some(number) = stored.strip_prefix("slot_") else { return Some(stored.to_owned()) };
    Some(match number.parse::<usize>().ok()? {
        0 => "list".to_owned(),
        1 => "sidebar".to_owned(),
        2 => "below_name".to_owned(),
        n => format!("sidebar.team.{}", COLOURS.get(n - 3)?),
    })
}

fn file(version: i32) -> &'static str {
    if version >= DIMENSIONS_FOLDER { "data/minecraft/scoreboard.dat" } else { "data/scoreboard.dat" }
}

type Lost = BTreeMap<String, u64>;

fn lose(lost: &mut Lost, what: impl Into<String>) {
    *lost.entry(what.into()).or_default() += 1;
}

/// Puts a value where there is none: since 26.1 the game leaves out what is as usual.
fn usual(c: &mut Compound, key: &str, value: Tag) {
    if !c.contains_key(key) {
        c.insert(key, value);
    }
}

/// The scoreboard of a source, as it keeps it.
pub(super) enum Scoreboard {
    /// The `data` of the file, and its data version.
    Java(Compound, i32),
    Bedrock(Compound),
    /// A file that could not be read.
    Unreadable,
}

/// Who in the new world a score goes to, besides those with a made-up name.
#[derive(Default)]
pub(super) struct Known<'a> {
    /// The Java name of the one player who comes along between the editions.
    pub name: Option<&'a str>,
    /// Their id in the Bedrock world.
    pub id: Option<i64>,
    /// The ids Bedrock's entities got, by the UUID they had.
    pub entities: HashMap<u128, i64>,
}

#[allow(clippy::cast_sign_loss)] // The four words of the number.
pub(super) fn uuid_number(ints: &[i32]) -> Option<u128> {
    <[i32; 4]>::try_from(ints).ok().map(|w| w.iter().fold(0, |n, w| (n << 32) | u128::from(*w as u32)))
}

impl Scoreboard {
    /// `None` where the source has none.
    pub(super) fn read(source: &Path, is_bedrock: bool, version: i32) -> Result<Option<Self>> {
        if is_bedrock {
            let world = bedrock_error(cubit_bedrock::World::open(source))?;
            let Some(bytes) = bedrock_error(world.db.get(BEDROCK_KEY.as_bytes()))? else { return Ok(None) };
            let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Bedrock).ok().map(|(doc, _)| doc.tag);
            return Ok(Some(match doc {
                Some(Tag::Compound(c)) => Self::Bedrock(c),
                _ => Self::Unreadable,
            }));
        }
        // A world moved to the new folder by hand may hold both: the one its version reads.
        let path = source.join(file(version));
        if !path.is_file() {
            return Ok(None);
        }
        let Some(mut doc) = read_compound(&path) else { return Ok(Some(Self::Unreadable)) };
        // The game's own: since 1.12 beside the data, else as old as the world.
        let saved = doc.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok()).unwrap_or(version);
        Ok(Some(match doc.remove("data") {
            Some(Tag::Compound(data)) => Self::Java(data, saved),
            _ => Self::Unreadable,
        }))
    }

    /// Writes it into the new world; returns a note on it.
    pub(super) fn write(
        self,
        world: &Path,
        target: Target,
        known: &Known<'_>,
        lost: &mut Lost,
    ) -> Result<Option<String>> {
        let (count, scores) = match &self {
            Self::Unreadable => return Ok(Some("The scoreboard could not be read.".to_owned())),
            Self::Java(c, _) => {
                (compound_list(c, "Objectives").count(), compound_list(c, "PlayerScores").count())
            }
            Self::Bedrock(c) => (
                compound_list(c, "Objectives").count(),
                compound_list(c, "Objectives").map(|o| compound_list(o, "Scores").count()).sum(),
            ),
        };
        let teams = matches!(&self, Self::Java(c, _) if compound_list(c, "Teams").next().is_some());
        if count == 0 && !teams {
            return Ok(None);
        }
        match (self, target) {
            (Self::Java(mut data, from), Target::Java(version)) => {
                let kept = if from <= version { from } else { version };
                if from > version {
                    older(&mut data, from, version, lost)?;
                }
                let mut doc = Compound::new();
                doc.insert("data", Tag::Compound(data));
                doc.insert("DataVersion", Tag::Int(kept));
                write_gz(&world.join(file(version)), &NamedTag::new(Tag::Compound(doc)))?;
            }
            (Self::Java(data, from), Target::Bedrock) => {
                let made = to_bedrock(&data, from, known, lost)?;
                write_bedrock(world, &made)?;
            }
            (Self::Bedrock(data), Target::Java(version)) => {
                // In the form of today's, then as an older version's would be.
                let mut made = to_java(&data, known, lost)?;
                let form = cubit_bedrock::JAVA_DOCUMENT_VERSION;
                if version < form {
                    older(&mut made, form, version, lost)?;
                }
                let mut doc = Compound::new();
                doc.insert("data", Tag::Compound(made));
                doc.insert("DataVersion", Tag::Int(version.min(form)));
                write_gz(&world.join(file(version)), &NamedTag::new(Tag::Compound(doc)))?;
            }
            _ => return Err(error("a Bedrock world is not converted to Bedrock")),
        }
        if count == 0 {
            return Ok(None);
        }
        let of = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let mut note =
            format!("The scoreboard is converted: {}, {}", of(count, "objective"), of(scores, "score"));
        note.push_str(match target {
            Target::Bedrock if known.name.is_none() && known.id.is_some() => {
                ". The player's own are under their Java name, as a made-up one's."
            }
            _ => ".",
        });
        Ok(Some(note))
    }
}

// ----- Older Java versions

/// What an objective counts, as the older version names it; `None` for what it does not have.
fn criterion(name: &str, names: &Names) -> Option<String> {
    let Some((kind, what)) = name.split_once(':') else {
        // `health`, `deathCount`, `teamkill.red` and the like are what they were.
        return Some(name.to_owned());
    };
    let spaced = |s: &str| s.replacen('.', ":", 1);
    let dotted = |s: &str| s.replacen(':', ".", 1);
    let kind = spaced(kind);
    let made = names.statistic(&kind, &spaced(what))?;
    Some(format!("{}:{}", dotted(&kind), dotted(&made)))
}

/// `data` of a scoreboard of version `from` in the form of the older `to`.
fn older(data: &mut Compound, from: i32, to: i32, lost: &mut Lost) -> Result<()> {
    let names = Names::new(from, to);
    let text = |t: &Tag| cubit_datafix::text(t, from, to);
    let plain = |t: &str| text(&Tag::String(t.into()));
    let long = |name: Option<&str>| to < V1_18 && name.is_some_and(|n| n.chars().count() > LONGEST);

    let mut objectives = Vec::new();
    for o in compound_list(data, "Objectives") {
        let mut o = o.clone();
        let name = o.get_str("Name").unwrap_or_default().to_owned();
        if long(Some(&name)) {
            lose(lost, "names of objectives past 16 letters, which that version cuts short");
        }
        usual(&mut o, "CriteriaName", Tag::String("dummy".into()));
        let counted = o.get_str("CriteriaName").unwrap_or("dummy");
        match criterion(counted, &names) {
            Some(now) => o.insert("CriteriaName", Tag::String(now.into())),
            None => {
                lose(
                    lost,
                    format!("the counting of {counted} by a scoreboard, which that version does not have"),
                );
                o.insert("CriteriaName", Tag::String("dummy".into()))
            }
        };
        let shown = o.get("DisplayName").map_or_else(|| plain(&name), text);
        o.insert("DisplayName", shown);
        usual(&mut o, "RenderType", Tag::String("integer".into()));
        if to >= V1_20_3 {
            usual(&mut o, "display_auto_update", Tag::Byte(0));
        } else {
            o.remove("display_auto_update");
            if o.remove("format").is_some() {
                lose(lost, "the look of an objective's numbers");
            }
        }
        objectives.push(Tag::Compound(o));
    }
    data.insert("Objectives", list(objectives)?);

    let mut scores = Vec::new();
    for s in compound_list(data, "PlayerScores") {
        let mut s = s.clone();
        usual(&mut s, "Score", Tag::Int(0));
        usual(&mut s, "Locked", Tag::Byte(0));
        if to >= V1_20_3 {
            if let Some(shown) = s.get("display").map(text) {
                s.insert("display", shown);
            }
        } else if s.remove("display").is_some() | s.remove("format").is_some() {
            lose(lost, "the look of a score");
        }
        scores.push(Tag::Compound(s));
    }
    data.insert("PlayerScores", list(scores)?);

    let mut teams = Vec::new();
    for t in compound_list(data, "Teams") {
        let mut t = t.clone();
        let name = t.get_str("Name").unwrap_or_default().to_owned();
        if long(Some(&name)) {
            lose(lost, "names of teams past 16 letters, which that version cuts short");
        }
        for (key, value) in
            [("DisplayName", name.as_str()), ("MemberNamePrefix", ""), ("MemberNameSuffix", "")]
        {
            let shown = t.get(key).map_or_else(|| plain(value), text);
            t.insert(key, shown);
        }
        for (key, value) in [
            ("NameTagVisibility", "always"),
            ("DeathMessageVisibility", "always"),
            ("CollisionRule", "always"),
            ("TeamColor", "reset"),
        ] {
            usual(&mut t, key, Tag::String(value.into()));
        }
        for key in ["AllowFriendlyFire", "SeeFriendlyInvisibles"] {
            usual(&mut t, key, Tag::Byte(1));
        }
        usual(&mut t, "Players", list(Vec::new())?);
        teams.push(Tag::Compound(t));
    }
    data.insert("Teams", list(teams)?);

    if to < V1_20_2
        && let Some(slots) = data.get_compound("DisplaySlots")
    {
        let mut by_number = Compound::new();
        for (place, objective) in slots.iter() {
            let place = place.to_string_lossy();
            if let Some(n) = place_name(&place).as_deref().and_then(place_number) {
                by_number.insert(format!("slot_{n}").as_str(), objective.clone());
            }
        }
        data.insert("DisplaySlots", Tag::Compound(by_number));
    }
    Ok(())
}

// ----- Bedrock

/// How Bedrock says whose a score is.
const PLAYER: i8 = 1;
const ENTITY: i8 = 2;
const MADE_UP: i8 = 3;

fn to_bedrock(data: &Compound, from: i32, known: &Known<'_>, lost: &mut Lost) -> Result<Compound> {
    let mut entries: Vec<Tag> = Vec::new();
    let mut ids: HashMap<String, Option<i64>> = HashMap::new();
    let mut scores: HashMap<String, Vec<Tag>> = HashMap::new();
    for s in compound_list(data, "PlayerScores") {
        let (Some(who), Some(objective)) = (s.get_str("Name"), s.get_str("Objective")) else { continue };
        let id = *ids.entry(who.to_owned()).or_insert_with(|| {
            let mut e = Compound::new();
            match (parse_uuid(who), known.id) {
                (_, Some(id)) if known.name == Some(who) => {
                    e.insert("IdentityType", Tag::Byte(PLAYER));
                    e.insert("PlayerId", Tag::Long(id));
                }
                // An entity's; most are of mobs long gone, which Java never forgets.
                (Some(uuid), _) => {
                    e.insert("EntityID", Tag::Long(*known.entities.get(&uuid)?));
                    e.insert("IdentityType", Tag::Byte(ENTITY));
                }
                _ => {
                    e.insert("FakePlayerName", Tag::String(who.into()));
                    e.insert("IdentityType", Tag::Byte(MADE_UP));
                }
            }
            let id = i64::try_from(entries.len()).ok()? + 1;
            e.insert("ScoreboardId", Tag::Long(id));
            entries.push(Tag::Compound(e));
            Some(id)
        });
        let Some(id) = id else {
            lose(lost, "scores of entities the world does not hold any more");
            continue;
        };
        if s.contains_key("display") || s.contains_key("format") {
            lose(lost, "the look of a score");
        }
        let mut score = Compound::new();
        score.insert("Score", Tag::Int(s.get_i64("Score").and_then(|n| i32::try_from(n).ok()).unwrap_or(0)));
        score.insert("ScoreboardId", Tag::Long(id));
        scores.entry(objective.to_owned()).or_default().push(Tag::Compound(score));
    }

    let mut objectives = Vec::new();
    for o in compound_list(data, "Objectives") {
        let Some(name) = o.get_str("Name") else { continue };
        let (shown, unsaid) = match o.get("DisplayName") {
            None => (name.to_owned(), false),
            // Plain text with its codes.
            Some(t) if from < V1_13 => (t.as_str().unwrap_or(name).to_owned(), false),
            Some(t) => {
                bedrock_text(&cubit_datafix::text(t, from, cubit_bedrock::JAVA_DOCUMENT_VERSION), PLAIN)
            }
        };
        if unsaid {
            lose(lost, "the style of an objective's name");
        }
        match o.get_str("CriteriaName") {
            None | Some("dummy") => {}
            Some(counted) => {
                lose(
                    lost,
                    format!(
                        "the counting of {counted} by a scoreboard: Bedrock's keeps the numbers and counts none itself"
                    ),
                );
            }
        }
        if o.contains_key("format") {
            lose(lost, "the look of an objective's numbers");
        }
        let mut made = Compound::new();
        made.insert("Criteria", Tag::String("dummy".into()));
        made.insert("DisplayName", Tag::String(if shown.is_empty() { name.into() } else { shown.into() }));
        made.insert("Name", Tag::String(name.into()));
        made.insert("Scores", list(scores.remove(name).unwrap_or_default())?);
        objectives.push(Tag::Compound(made));
    }

    let mut shown = Vec::new();
    for (place, objective) in data.get_compound("DisplaySlots").into_iter().flat_map(Compound::iter) {
        let bedrock = match place_name(&place.to_string_lossy()).as_deref() {
            Some("list") => "list",
            Some("sidebar") => "sidebar",
            Some("below_name") => "belowname",
            _ => {
                lose(lost, "a sidebar for one team");
                continue;
            }
        };
        let mut d = Compound::new();
        d.insert("Name", Tag::String(bedrock.into()));
        d.insert("ObjectiveName", objective.clone());
        // The highest first, as Java shows them.
        d.insert("SortOrder", Tag::Byte(1));
        shown.push(Tag::Compound(d));
    }
    for _ in compound_list(data, "Teams") {
        lose(lost, "a team, which Bedrock does not have");
    }

    let mut out = Compound::new();
    out.insert("Criteria", list(Vec::new())?);
    out.insert("DisplayObjectives", list(shown)?);
    out.insert("LastUniqueID", Tag::Long(i64::try_from(entries.len()).unwrap_or(0)));
    out.insert("Entries", list(entries)?);
    out.insert("Objectives", list(objectives)?);
    Ok(out)
}

/// The `data` of a Java scoreboard in the form of 26.4.1.
fn to_java(data: &Compound, known: &Known<'_>, lost: &mut Lost) -> Result<Compound> {
    let mut who: HashMap<i64, String> = HashMap::new();
    for e in compound_list(data, "Entries") {
        let Some(id) = e.get_i64("ScoreboardId") else { continue };
        let name = match e.get_i64("IdentityType") {
            Some(3) => e.get_str("FakePlayerName").map(str::to_owned),
            Some(2) => e
                .get_i64("EntityID")
                .and_then(|id| uuid_number(&cubit_bedrock::entity_edit::uuid_of_unique_id(id)))
                .map(format_uuid),
            Some(1) if known.id.is_some() && e.get_i64("PlayerId") == known.id => {
                known.name.map(str::to_owned)
            }
            _ => None,
        };
        if let Some(name) = name {
            who.insert(id, name);
        }
    }
    let (mut objectives, mut scores) = (Vec::new(), Vec::new());
    for o in compound_list(data, "Objectives") {
        let Some(name) = o.get_str("Name") else { continue };
        let mut made = Compound::new();
        made.insert("CriteriaName", Tag::String("dummy".into()));
        made.insert("DisplayName", Tag::String(o.get_str("DisplayName").unwrap_or(name).into()));
        made.insert("Name", Tag::String(name.into()));
        objectives.push(Tag::Compound(made));
        for s in compound_list(o, "Scores") {
            let Some(name_of) = s.get_i64("ScoreboardId").and_then(|id| who.get(&id)) else {
                lose(lost, "scores of players whose Java name is not known");
                continue;
            };
            let mut score = Compound::new();
            score.insert("Name", Tag::String(name_of.as_str().into()));
            score.insert("Objective", Tag::String(name.into()));
            score.insert(
                "Score",
                Tag::Int(s.get_i64("Score").and_then(|n| i32::try_from(n).ok()).unwrap_or(0)),
            );
            score.insert("Locked", Tag::Byte(1));
            scores.push(Tag::Compound(score));
        }
    }
    let mut slots = Compound::new();
    for d in compound_list(data, "DisplayObjectives") {
        let place = match d.get_str("Name") {
            Some("belowname") => "below_name",
            Some(name @ ("list" | "sidebar")) => name,
            _ => continue,
        };
        if d.get_i64("SortOrder") == Some(0) {
            lose(lost, "a scoreboard shown with the lowest first");
        }
        if let Some(objective) = d.get("ObjectiveName") {
            slots.insert(place, objective.clone());
        }
    }
    let mut out = Compound::new();
    out.insert("Objectives", list(objectives)?);
    out.insert("PlayerScores", list(scores)?);
    out.insert("DisplaySlots", Tag::Compound(slots));
    out.insert("Teams", list(Vec::new())?);
    Ok(out)
}

fn write_bedrock(world: &Path, board: &Compound) -> Result<()> {
    let mut made = bedrock_error(cubit_bedrock::World::open(world))?;
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(board.clone())), Flavor::Bedrock)
        .map_err(|e| Error::Edit { reason: e.to_string() })?;
    bedrock_error(made.db.write(&[cubit_leveldb::Change::Put(BEDROCK_KEY.into(), bytes)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(text: &str) -> Compound {
        match cubit_nbt::snbt::parse(text) {
            Ok(Tag::Compound(c)) => c,
            other => panic!("{other:?}"),
        }
    }
    fn show(c: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(&Tag::Compound(c.clone()))
    }

    /// As the 26.4.1 server saves one.
    fn board() -> Compound {
        snbt(
            r##"{PlayerScores: [
              {Name: "Alice", Objective: "kills", Score: 5, Locked: 1b, display: "Ali", format: {type: "minecraft:blank"}},
              {Name: "Alice", Objective: "trig"},
              {Name: "#fake", Objective: "kills", Score: -7, Locked: 1b},
              {Name: "0b6a5184-cb8a-4257-aca3-2da4f8a03063", Objective: "kills", Score: 11, Locked: 1b},
              {Name: "00000000-cb8a-4257-aca3-2da4f8a03063", Objective: "kills", Score: 12, Locked: 1b}],
             DisplaySlots: {sidebar: "kills", below_name: "hp", "sidebar.team.red": "mined"},
             Objectives: [
              {Name: "kills", DisplayName: {text: "Kills", color: "red", bold: 1b}},
              {Name: "hp", DisplayName: "hp", CriteriaName: "health", RenderType: "hearts"},
              {Name: "trig", DisplayName: "trig", CriteriaName: "trigger"},
              {Name: "mined", DisplayName: "mined", CriteriaName: "minecraft.mined:minecraft.short_grass"},
              {Name: "ghast", DisplayName: "g", CriteriaName: "minecraft.custom:minecraft.happy_ghast_one_cm"}],
             Teams: [{Name: "red", DisplayName: "Reds", TeamColor: "red", Players: ["Alice"], AllowFriendlyFire: 0b}]}"##,
        )
    }

    #[test]
    fn an_older_version_gets_its_own_form() {
        let (mut b, mut lost) = (board(), Lost::new());
        older(&mut b, 5141, 1976, &mut lost).unwrap();
        let text = show(&b);
        for kept in [
            r#"CriteriaName: "minecraft.mined:minecraft.grass""#,
            r#"slot_1: "kills""#,
            r#"slot_2: "hp""#,
            r#"slot_15: "mined""#,
            r#"NameTagVisibility: "always""#,
            r#"RenderType: "integer""#,
            "Locked: 0b",
        ] {
            assert!(text.contains(kept), "{kept}: {text}");
        }
        assert!(!text.contains("format") && !text.contains("display:") && !text.contains("happy"), "{text}");
        let name = compound_list(&b, "Objectives").next().unwrap().get_str("DisplayName").unwrap();
        assert!(name.starts_with('{') && name.contains(r#""color":"red""#), "{name}");
        assert!(lost.keys().any(|k| k.contains("happy_ghast_one_cm")), "{lost:?}");
        // 1.20.6 has the new names and texts as JSON.
        let mut b = board();
        older(&mut b, 5141, 3839, &mut Lost::new()).unwrap();
        assert!(show(&b).contains("sidebar.team.red") && show(&b).contains("minecraft:blank"));
    }

    #[test]
    fn bedrock_keeps_scores_by_whose_they_are() {
        let mut known = Known { name: Some("Alice"), id: Some(-7), entities: HashMap::new() };
        known.entities.insert(parse_uuid("0b6a5184-cb8a-4257-aca3-2da4f8a03063").unwrap(), 4_294_967_297);
        let mut lost = Lost::new();
        let b = to_bedrock(&board(), 5141, &known, &mut lost).unwrap();
        let text = show(&b);
        for kept in [
            r#"{IdentityType: 1b, PlayerId: -7L, ScoreboardId: 1L}"#,
            r##"{FakePlayerName: "#fake", IdentityType: 3b, ScoreboardId: 2L}"##,
            r#"{EntityID: 4294967297L, IdentityType: 2b, ScoreboardId: 3L}"#,
            r#"DisplayName: "§c§lKills""#,
            r#"{Name: "belowname", ObjectiveName: "hp", SortOrder: 1b}"#,
            "LastUniqueID: 3L",
        ] {
            assert!(text.contains(kept), "{kept}: {text}");
        }
        for named in ["scores of entities", "a team", "a sidebar for one team", "health", "trigger"] {
            assert!(lost.keys().any(|k| k.contains(named)), "{named}: {lost:?}");
        }
        // And back, whose they were.
        let back = to_java(&b, &known, &mut Lost::new()).unwrap();
        let of = |who: &str| {
            compound_list(&back, "PlayerScores")
                .find(|s| s.get_str("Name") == Some(who) && s.get_str("Objective") == Some("kills"))
                .and_then(|s| s.get_i64("Score"))
        };
        assert_eq!((of("Alice"), of("#fake")), (Some(5), Some(-7)));
        let entity = uuid_number(&cubit_bedrock::entity_edit::uuid_of_unique_id(4_294_967_297)).unwrap();
        assert_eq!(of(&format_uuid(entity)), Some(11));
    }
}
