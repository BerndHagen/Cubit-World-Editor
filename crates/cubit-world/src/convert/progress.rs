//! What the players of a converted world have done: their statistics, their
//! advancements and the recipes they know, in an older Java version's names.
//! What that version does not have is left out.
//!
//! Bedrock keeps the recipes a player knows, under its own names, and neither
//! of the others in the world.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_chunk::BlockState;
use cubit_json::Json;
use cubit_nbt::{Compound, List, Tag};
use cubit_registry::Progress;

use super::Conversion;
use crate::clipboard::state_between;
use crate::layout::DIMENSIONS_FOLDER;
use crate::substitutes::same_biome;
use crate::{Error, Result};

/// The first data version of 1.17, which gave a statistic its right name.
const V1_17: i32 = 2724;
/// The first data version of 1.19, whose cats are told apart by name rather than by picture.
const V1_19: i32 = 3105;
/// The first data version of 1.21.5.
const V1_21_5: i32 = 4325;

fn bare(name: &str) -> Option<&str> {
    match name.split_once(':') {
        Some(("minecraft", name)) => Some(name),
        Some(_) => None,
        None => Some(name),
    }
}

/// Names of one version in an older one; `None` for what that does not have.
pub(super) struct Names {
    from: i32,
    to: i32,
    has: &'static Progress,
}

impl Names {
    pub(super) fn new(from: i32, to: i32) -> Self {
        Self { from, to, has: cubit_registry::progress(to) }
    }

    fn block(&self, name: &str) -> Option<String> {
        state_between(&BlockState::new(name), self.from, self.to).map(|s| s.name)
    }

    fn item(&self, name: &str) -> Option<String> {
        let mut c = Compound::new();
        c.insert("id", Tag::String(name.into()));
        if self.from >= cubit_datafix::V1_20_5 {
            c.insert("count", Tag::Int(1));
        } else {
            c.insert("Count", Tag::Byte(1));
        }
        cubit_datafix::item(&mut c, self.from, self.to, &mut cubit_datafix::Report::default());
        c.get_str("id").filter(|id| cubit_registry::item(self.to, id).is_some()).map(str::to_owned)
    }

    fn entity(&self, name: &str) -> Option<String> {
        let mut c = Compound::new();
        c.insert("id", Tag::String(name.into()));
        cubit_datafix::entity(&mut c, self.from, self.to, &mut cubit_datafix::Report::default());
        c.get_str("id").filter(|id| cubit_registry::has_entity(self.to, id)).map(str::to_owned)
    }

    pub(super) fn statistic(&self, kind: &str, name: &str) -> Option<String> {
        match bare(kind)? {
            "mined" => self.block(name),
            "crafted" | "used" | "broken" | "picked_up" | "dropped" => self.item(name),
            "killed" | "killed_by" => self.entity(name),
            "custom" => {
                let name = match bare(name)? {
                    "play_time" if self.to < V1_17 => "play_one_minute",
                    name => name,
                };
                self.has.statistic(name).then(|| format!("minecraft:{name}"))
            }
            _ => None,
        }
    }

    fn advancement(&self, name: &str) -> Option<String> {
        let name = match bare(name)? {
            "adventure/use_lodestone" if self.to < V1_21_5 => "nether/use_lodestone",
            name => name,
        };
        if self.has.advancement(name) {
            return Some(format!("minecraft:{name}"));
        }
        // One that teaches a recipe is named after it.
        let (folder, recipe) = name.strip_prefix("recipes/")?.rsplit_once('/')?;
        let recipe = self.recipe(recipe)?;
        let name = format!("recipes/{folder}/{}", bare(&recipe)?);
        self.has.advancement(&name).then(|| format!("minecraft:{name}"))
    }

    /// What a criterion of an advancement (as the older version names it) is
    /// called there: many are named after a biome, a creature or an item.
    fn criterion(&self, advancement: &str, name: &str) -> Option<String> {
        let advancement = bare(advancement)?;
        let is = |n: &String| self.has.criterion(advancement, n);
        if let Some(cat) = bare(name).filter(|_| self.to < V1_19) {
            let picture = format!("textures/entity/cat/{cat}.png");
            if is(&picture) {
                return Some(picture);
            }
        }
        Some(name.to_owned())
            .filter(is)
            .or_else(|| same_biome(name, self.from, self.to).filter(is))
            .or_else(|| self.entity(name).filter(is))
            .or_else(|| self.item(name).filter(is))
    }

    fn recipe(&self, name: &str) -> Option<String> {
        let bare_name = bare(name)?;
        if self.has.recipe(bare_name) {
            return Some(format!("minecraft:{bare_name}"));
        }
        // Most are named after what they make.
        let item = self.item(&format!("minecraft:{bare_name}"))?;
        self.has.recipe(bare(&item)?).then_some(item)
    }
}

/// The parts of a file with what is lost under what name.
struct Lost(BTreeMap<String, u64>);

impl Lost {
    fn note(&mut self, what: &str) {
        *self.0.entry(format!("{what} that version does not have")).or_default() += 1;
    }
}

/// `{"stats": {"<kind>": {"<name>": n}}}` in the older version's names.
fn statistics(json: &Json, names: &Names, lost: &mut Lost) -> Option<Json> {
    let kinds = json.get("stats")?.as_object()?;
    let mut out = Vec::new();
    for (kind, counts) in kinds {
        // Two things of today can be one of before: their counts are added.
        let mut kept: Vec<(String, f64)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for (name, n) in counts.as_object().unwrap_or(&[]) {
            let Some(n) = n.as_f64() else { continue };
            let Some(name) = names.statistic(kind, name) else {
                lost.note("statistics of things");
                continue;
            };
            match at.get(&name) {
                Some(i) => kept[*i].1 = (kept[*i].1 + n).min(f64::from(i32::MAX)),
                None => {
                    at.insert(name.clone(), kept.len());
                    kept.push((name, n));
                }
            }
        }
        if !kept.is_empty() {
            let kept = kept.into_iter().map(|(name, n)| (name, Json::Number(n))).collect();
            out.push((kind.clone(), Json::Object(kept)));
        }
    }
    let version = Json::Number(f64::from(names.to));
    Some(Json::Object(vec![("stats".to_owned(), Json::Object(out)), ("DataVersion".to_owned(), version)]))
}

/// `{"<advancement>": {"criteria": {"<name>": "<when>"}, "done": b}}` likewise.
fn advancements(json: &Json, names: &Names, lost: &mut Lost) -> Option<Json> {
    let mut out: Vec<(String, Json)> = Vec::new();
    for (name, progress) in json.as_object()? {
        // The data version, and whatever else is no advancement.
        let Some(criteria) = progress.get("criteria").and_then(Json::as_object) else { continue };
        let Some(name) = names.advancement(name) else {
            lost.note("advancements");
            continue;
        };
        let mut kept: Vec<(String, Json)> = Vec::new();
        for (criterion, when) in criteria {
            match names.criterion(&name, criterion) {
                Some(c) if kept.iter().any(|(k, _)| *k == c) => {}
                Some(c) => kept.push((c, when.clone())),
                None => lost.note("steps of advancements,"),
            }
        }
        if kept.is_empty() || out.iter().any(|(n, _)| *n == name) {
            continue;
        }
        // Whether it is done the game works out from the criteria.
        let done = Json::Bool(progress.get("done").and_then(Json::as_bool).unwrap_or(false));
        let entry = vec![("criteria".to_owned(), Json::Object(kept)), ("done".to_owned(), done)];
        out.push((name, Json::Object(entry)));
    }
    out.push(("DataVersion".to_owned(), Json::Number(f64::from(names.to))));
    Some(Json::Object(out))
}

/// A player's recipe book of version `from` in the older version `to`.
pub(super) fn recipe_book(
    mut book: Compound,
    from: i32,
    to: i32,
    lost: &mut BTreeMap<String, u64>,
) -> Result<Compound> {
    let names = Names::new(from, to);
    let mut gone = Lost(BTreeMap::new());
    for key in ["recipes", "toBeDisplayed"] {
        let Some(known) = book.get_list(key) else { continue };
        let mut kept = Vec::new();
        for name in known.iter().filter_map(Tag::as_str) {
            match names.recipe(name).map(|n| Tag::String(n.into())) {
                Some(n) if kept.contains(&n) => {}
                Some(n) => kept.push(n),
                None if key == "recipes" => gone.note("recipes"),
                None => {}
            }
        }
        book.insert(key, super::list(kept)?);
    }
    for (what, n) in gone.0 {
        *lost.entry(what).or_default() += n;
    }
    Ok(book)
}

/// The recipes a Java player's book of version `from` knows, as Bedrock
/// names them; those it does not have are counted in `lost`.
pub(super) fn bedrock_recipes(book: &Compound, from: i32, lost: &mut Vec<String>) -> Vec<&'static str> {
    let names = Names::new(from, cubit_chunk::BLOCK_BIOMES);
    let mut out = Vec::new();
    for known in book.get_list("recipes").into_iter().flat_map(List::iter).filter_map(Tag::as_str) {
        let name = names.recipe(known);
        let same = name.as_deref().and_then(bare).and_then(|n| {
            cubit_registry::bedrock::recipes().iter().find(|(java, _)| *java == n).map(|(_, b)| b)
        });
        match same {
            Some(same) => out.extend(same.iter().copied().filter(|b| !out.contains(b)).collect::<Vec<_>>()),
            None => lost.push("recipes a player knows that Bedrock does not have or name".to_owned()),
        }
    }
    out
}

/// The book of a Java player of `version` who knows what a Bedrock player does.
pub(super) fn java_book(known: &[&str], version: i32) -> Result<Compound> {
    let names = Names::new(cubit_chunk::BLOCK_BIOMES, version);
    let mut recipes: Vec<Tag> = Vec::new();
    for (java, same) in cubit_registry::bedrock::recipes() {
        if same.iter().any(|b| known.contains(b))
            && let Some(name) = names.recipe(java).map(|n| Tag::String(n.into()))
            && !recipes.contains(&name)
        {
            recipes.push(name);
        }
    }
    let mut book = Compound::new();
    book.insert("recipes", super::list(recipes)?);
    book.insert("toBeDisplayed", super::list(Vec::new())?);
    Ok(book)
}

type Turn = fn(&Json, &Names, &mut Lost) -> Option<Json>;

impl Conversion<'_> {
    /// The statistics and advancements of every player of a Java world in an
    /// older one; returns notes on them.
    pub(super) fn java_progress(
        &self,
        source: &Path,
        world: &Path,
        version: i32,
        lost: &mut BTreeMap<String, u64>,
    ) -> Result<Vec<String>> {
        let mut notes = Vec::new();
        let kinds: [(&str, Turn); 2] = [("stats", statistics), ("advancements", advancements)];
        for (kind, turn) in kinds {
            let from = source.join(folder(kind, self.stage.world_version()));
            let entries = match std::fs::read_dir(&from) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io(&from, e)),
            };
            let to = world.join(folder(kind, version));
            for entry in entries {
                let name = entry.map_err(|e| Error::io(&from, e))?.file_name();
                let path = from.join(&name);
                if path.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                let bytes = std::fs::read(&path).map_err(|e| Error::io(&path, e))?;
                let json = cubit_json::parse(&bytes).ok();
                let saved = json.as_ref().and_then(|j| j.get("DataVersion")?.as_f64());
                #[allow(clippy::cast_possible_truncation)] // A data version.
                let saved = saved.map_or(0, |n| n as i32);
                let mut gone = Lost(BTreeMap::new());
                let made = if saved <= version {
                    // The new game upgrades what an older one saved, as it would have.
                    json.map(|_| bytes)
                } else {
                    json.and_then(|j| turn(&j, &Names::new(saved, version), &mut gone))
                        .map(|j| j.to_string().into_bytes())
                };
                let Some(made) = made else {
                    notes.push(format!("{kind}/{} could not be read.", name.to_string_lossy()));
                    continue;
                };
                std::fs::create_dir_all(&to).map_err(|e| Error::io(&to, e))?;
                let path = to.join(&name);
                std::fs::write(&path, made).map_err(|e| Error::io(&path, e))?;
                for (what, n) in gone.0 {
                    *lost.entry(what).or_default() += n;
                }
            }
        }
        Ok(notes)
    }
}

/// Where a Java world keeps its players' `stats` or `advancements`.
fn folder(kind: &str, version: i32) -> String {
    if version >= DIMENSIONS_FOLDER { format!("players/{kind}") } else { kind.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Json {
        cubit_json::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn statistics_take_the_older_names() {
        let mut lost = Lost(BTreeMap::new());
        let new = json(
            r#"{"stats":{"minecraft:mined":{"minecraft:short_grass":3,"minecraft:pale_oak_log":2,"minecraft:dirt_path":4},
            "minecraft:custom":{"minecraft:play_time":500,"minecraft:nautilus_one_cm":7,"minecraft:jump":9},
            "minecraft:crafted":{"minecraft:iron_chain":1,"minecraft:turtle_scute":2},
            "minecraft:killed":{"minecraft:zombified_piglin":5,"minecraft:creaking":1}},"DataVersion":5141}"#,
        );
        let made = statistics(&new, &Names::new(5141, 1976), &mut lost).unwrap();
        let want = json(
            r#"{"stats":{"minecraft:mined":{"minecraft:grass":3,"minecraft:grass_path":4},
            "minecraft:custom":{"minecraft:play_one_minute":500,"minecraft:jump":9},
            "minecraft:crafted":{"minecraft:scute":2},
            "minecraft:killed":{"minecraft:zombie_pigman":5}},"DataVersion":1976}"#,
        );
        assert_eq!(made, want);
        assert_eq!(lost.0.values().sum::<u64>(), 4, "{:?}", lost.0);
    }

    #[test]
    fn advancements_keep_their_steps() {
        let mut lost = Lost(BTreeMap::new());
        let new = json(
            r#"{"minecraft:adventure/adventuring_time":{"criteria":{"minecraft:snowy_plains":"2026-01-01 10:00:00 +0000",
              "minecraft:windswept_hills":"a","minecraft:cherry_grove":"b"},"done":false},
            "minecraft:husbandry/complete_catalogue":{"criteria":{"minecraft:tabby":"c"},"done":false},
            "minecraft:adventure/use_lodestone":{"criteria":{"use_lodestone":"d"},"done":true},
            "minecraft:adventure/kill_a_mob":{"criteria":{"minecraft:zombified_piglin":"e"},"done":true},
            "minecraft:recipes/misc/stick":{"criteria":{"has_planks":"f"},"done":true},
            "minecraft:adventure/heart_transplanter":{"criteria":{"x":"g"},"done":true},"DataVersion":5141}"#,
        );
        let made = advancements(&new, &Names::new(5141, 2586), &mut lost).unwrap().to_string();
        for kept in [
            "minecraft:snowy_tundra\":\"2026",
            "minecraft:mountains",
            "nether/use_lodestone",
            "cat/tabby.png",
        ] {
            assert!(made.contains(kept), "{kept}: {made}");
        }
        assert!(
            made.ends_with(r#""DataVersion":2586}"#) && !made.contains("cherry") && !made.contains("heart")
        );
        let old = advancements(&new, &Names::new(5141, 1976), &mut lost).unwrap().to_string();
        assert!(old.contains("minecraft:zombie_pigman") && !old.contains("lodestone"), "{old}");
    }
}
