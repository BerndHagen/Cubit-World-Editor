//! What players make progress in: the custom statistics, the advancements
//! with their criteria and the recipes of each version, from
//! `data/progress.txt`, written by `tools/registry/progress.mjs`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, PoisonError};

const TABLE: &str = include_str!("../data/progress.txt");

/// What one version has, by names without `minecraft:`.
#[derive(Debug, Default)]
pub struct Progress {
    statistics: HashSet<&'static str>,
    recipes: HashSet<&'static str>,
    advancements: HashMap<&'static str, HashSet<&'static str>>,
}

impl Progress {
    /// Whether it counts a custom statistic, such as `jump`.
    pub fn statistic(&self, name: &str) -> bool {
        self.statistics.contains(name)
    }

    /// Whether it has a recipe, such as `oak_planks`.
    pub fn recipe(&self, name: &str) -> bool {
        self.recipes.contains(name)
    }

    /// Whether it has an advancement, such as `story/mine_stone`.
    pub fn advancement(&self, name: &str) -> bool {
        self.advancements.contains_key(name)
    }

    /// Whether an advancement has a criterion. Those that teach a recipe
    /// (`recipes/...`) are taken to have any.
    pub fn criterion(&self, advancement: &str, name: &str) -> bool {
        self.advancements
            .get(advancement)
            .is_some_and(|c| advancement.starts_with("recipes/") || c.contains(name))
    }
}

/// Whether one of the spans, such as `1976-` or `1976-4189`, holds the version.
fn within(spans: &str, version: i32) -> bool {
    spans.split(' ').filter_map(|s| s.split_once('-')).any(|(from, to)| {
        from.parse::<i32>().is_ok_and(|from| from <= version)
            && (to.is_empty() || to.parse::<i32>().is_ok_and(|to| version <= to))
    })
}

fn parse(version: i32) -> Progress {
    let mut out = Progress::default();
    for line in TABLE.lines().filter(|l| !l.starts_with('#')) {
        let Some((what, spans)) = line.rsplit_once('\t') else { continue };
        if !within(spans, version) {
            continue;
        }
        let Some((kind, name)) = what.split_once('\t') else { continue };
        match (kind, name.split_once('\t')) {
            ("stat", _) => {
                out.statistics.insert(name);
            }
            ("recipe", _) => {
                out.recipes.insert(name);
            }
            ("advancement", _) => {
                out.advancements.entry(name).or_default();
            }
            ("criterion", Some((of, name))) => {
                out.advancements.entry(of).or_default().insert(name);
            }
            _ => {}
        }
    }
    out
}

/// What a version has that a world can be converted to.
pub fn progress(data_version: i32) -> &'static Progress {
    static PARSED: OnceLock<Mutex<HashMap<i32, &'static Progress>>> = OnceLock::new();
    let mut parsed = PARSED.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner);
    // Kept for good, as the tables themselves are.
    parsed.entry(data_version).or_insert_with(|| Box::leak(Box::new(parse(data_version))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_version_has_its_own() {
        let (old, new) = (progress(1976), progress(5141));
        assert!(old.statistic("play_one_minute") && !old.statistic("play_time"));
        assert!(!new.statistic("play_one_minute") && new.statistic("play_time") && new.statistic("jump"));
        assert!(progress(4189).advancement("nether/use_lodestone"));
        assert!(!new.advancement("nether/use_lodestone") && new.advancement("adventure/use_lodestone"));
        assert!(new.criterion("adventure/adventuring_time", "minecraft:snowy_plains"));
        assert!(old.criterion("adventure/adventuring_time", "minecraft:snowy_tundra"));
        assert!(!old.criterion("adventure/adventuring_time", "minecraft:snowy_plains"));
        assert!(old.recipe("stick") && !old.recipe("cherry_planks") && new.recipe("cherry_planks"));
    }
}
