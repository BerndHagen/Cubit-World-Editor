//! Map items between the editions. Both keep what a map shows apart from the
//! item: Java under a number, Bedrock under an id of 64 bits. An item just
//! converted names the one its source had; [`settle`] makes that the one the
//! target world has, or takes it out where the map stays behind.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use cubit_bedrock::convert::MAP_IDS;
use cubit_bedrock::map_marks::MARKS;
use cubit_nbt::{Compound, List, Tag};

/// The maps that go along with a world, by what their items are to say.
#[derive(Debug)]
pub(crate) enum MapNumbers {
    /// The Java maps there are in the new Bedrock world.
    ToBedrock(MarkedMaps),
    /// The Java number each Bedrock map gets, and what it marks, which its
    /// items are to say (`map_decorations`).
    ToJava(HashMap<i64, (i32, Compound)>),
}

/// The Java maps that go to a Bedrock world, by number, and what the items
/// met so far mark on them: Java keeps that with the item, Bedrock with the map.
#[derive(Debug, Default)]
pub(crate) struct MarkedMaps(Mutex<HashMap<i64, Compound>>);

impl MarkedMaps {
    pub fn new(numbers: impl IntoIterator<Item = i64>) -> Self {
        Self(Mutex::new(numbers.into_iter().map(|n| (n, Compound::new())).collect()))
    }

    fn has(&self, number: i64) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&number)
    }

    fn mark(&self, number: i64, marks: &Compound) {
        let mut maps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(there) = maps.get_mut(&number) else { return };
        for (_, mark) in marks.iter() {
            // Copies of an item mark the same.
            if !there.iter().any(|(_, m)| m == mark) {
                there.insert(there.len().to_string(), mark.clone());
            }
        }
    }

    /// What the items mark on map `number`, as entries of `map_decorations`.
    pub fn marks(&self, number: i64) -> Vec<Compound> {
        let maps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let marks = maps.get(&number).into_iter().flat_map(Compound::iter);
        marks.filter_map(|(_, m)| m.as_compound().cloned()).collect()
    }
}

/// The id a Bedrock world of Cubit's making gives Java map `number`; the
/// four after it are of the larger maps around it, as the game makes them.
pub(crate) fn bedrock_id(number: i64) -> i64 {
    number * MAP_IDS + 1
}

/// The Java number of a Bedrock map with such an id.
pub(crate) fn number_of(id: i64) -> Option<i64> {
    id.checked_sub(1).filter(|n| *n >= 0 && n % MAP_IDS == 0).map(|n| n / MAP_IDS)
}

/// Points every map item in `c` to its map, `maps` being those that go along.
pub(crate) fn settle(c: &mut Compound, maps: Option<&MapNumbers>, lost: &mut Vec<String>) {
    // Bedrock's as `bedrock_stack` leaves it, Java's as `java_stack` and the forms of older versions do.
    let marks = c.remove(MARKS);
    for key in ["map_uuid", "minecraft:map_id", "map"] {
        let Some(&Tag::Long(n)) = c.get(key) else { continue };
        let found = match maps {
            Some(MapNumbers::ToBedrock(there)) => number_of(n).filter(|n| there.has(*n)).map(|n| {
                if let Some(Tag::Compound(marks)) = &marks {
                    there.mark(n, marks);
                }
                Tag::Long(bedrock_id(n))
            }),
            Some(MapNumbers::ToJava(numbers)) => numbers.get(&n).map(|(n, marks)| {
                if !marks.is_empty() {
                    c.insert("minecraft:map_decorations", Tag::Compound(marks.clone()));
                }
                Tag::Int(*n)
            }),
            None => None,
        };
        match found {
            Some(tag) => {
                c.insert(key, tag);
            }
            None => {
                c.remove(key);
                c.remove("map_display_players");
                lost.push("what a map shows".to_owned());
            }
        }
    }
    let keys: Vec<String> = c
        .iter()
        .filter(|(_, v)| matches!(v, Tag::Compound(_) | Tag::List(_)))
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    for key in keys {
        match c.get_mut(&key) {
            Some(Tag::Compound(inner)) => settle(inner, maps, lost),
            Some(Tag::List(l)) if l.iter().any(|t| t.as_compound().is_some()) => {
                let items = l.iter().cloned().map(|t| match t {
                    Tag::Compound(mut inner) => {
                        settle(&mut inner, maps, lost);
                        Tag::Compound(inner)
                    }
                    other => other,
                });
                if let Ok(settled) = List::from_items(items.collect()) {
                    *l = settled;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_items_point_to_their_maps_or_to_none() {
        let snbt = |t: &str| match cubit_nbt::snbt::parse(t).unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        };
        let mut lost = Vec::new();
        let java = r#"{Items: [{id: "minecraft:filled_map", components: {"minecraft:map_id": -4294967293L}}, {id: "minecraft:filled_map", components: {"minecraft:map_id": 5L}}]}"#;
        let mut c = snbt(java);
        settle(
            &mut c,
            Some(&MapNumbers::ToJava(HashMap::from([(-4_294_967_293, (7, Compound::new()))]))),
            &mut lost,
        );
        assert_eq!(
            c,
            snbt(
                r#"{Items: [{id: "minecraft:filled_map", components: {"minecraft:map_id": 7}}, {id: "minecraft:filled_map", components: {}}]}"#
            )
        );
        assert_eq!(lost.len(), 1);
        let mut c = snbt("{tag: {map_display_players: 1b, map_uuid: 16L}}");
        let maps = MapNumbers::ToBedrock(MarkedMaps::new([3]));
        settle(&mut c, Some(&maps), &mut lost);
        assert_eq!(c, snbt("{tag: {map_display_players: 1b, map_uuid: 16L}}"));
        // What an item marks goes to its map, once however many show it.
        for _ in 0..2 {
            let mut marked = c.clone();
            if let Some(Tag::Compound(tag)) = marked.get_mut("tag") {
                tag.insert(MARKS, Tag::Compound(snbt(r#"{"+": {type: "minecraft:red_x", x: 5.0d}}"#)));
            }
            settle(&mut marked, Some(&maps), &mut lost);
            assert_eq!(marked, c);
        }
        let MapNumbers::ToBedrock(there) = &maps else { unreachable!() };
        assert_eq!(there.marks(3), [snbt(r#"{type: "minecraft:red_x", x: 5.0d}"#)]);
        settle(&mut c, None, &mut lost);
        assert_eq!((c, lost.len()), (snbt("{tag: {}}"), 2));
        // A Java item of a Java world is none of its business.
        let mut c = snbt("{map: 4}");
        settle(&mut c, None, &mut lost);
        assert_eq!(c, snbt("{map: 4}"));
        assert_eq!((number_of(bedrock_id(9)), number_of(18), number_of(-4)), (Some(9), None, None));
    }
}
