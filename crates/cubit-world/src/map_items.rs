//! Map items between the editions. Both keep what a map shows apart from the
//! item: Java under a number, Bedrock under an id of 64 bits. An item just
//! converted names the one its source had; [`settle`] makes that the one the
//! target world has, or takes it out where the map stays behind.

use std::collections::{HashMap, HashSet};

use cubit_bedrock::convert::MAP_IDS;
use cubit_nbt::{Compound, List, Tag};

/// The maps that go along with a world, by what their items are to say.
#[derive(Debug)]
pub(crate) enum MapNumbers {
    /// The numbers of the Java maps there are in the new Bedrock world.
    ToBedrock(HashSet<i64>),
    /// The Java number each Bedrock map gets.
    ToJava(HashMap<i64, i32>),
}

/// The id a Bedrock world of Cubit's making gives Java map `number`; the
/// four after it are of the larger maps around it, as the game makes them.
pub(crate) fn bedrock_id(number: i64) -> i64 {
    number * MAP_IDS + 1
}

/// The Java number of a Bedrock map with such an id.
pub(crate) fn number_of(id: i64) -> Option<i64> {
    (id > 0 && (id - 1) % MAP_IDS == 0).then(|| (id - 1) / MAP_IDS)
}

/// Points every map item in `c` to its map, `maps` being those that go along.
pub(crate) fn settle(c: &mut Compound, maps: Option<&MapNumbers>, lost: &mut Vec<String>) {
    // Bedrock's as `bedrock_stack` leaves it, Java's as `java_stack` and the forms of older versions do.
    for key in ["map_uuid", "minecraft:map_id", "map"] {
        let Some(Tag::Long(n)) = c.get(key) else { continue };
        let found = match maps {
            Some(MapNumbers::ToBedrock(there)) => {
                number_of(*n).filter(|n| there.contains(n)).map(|n| Tag::Long(bedrock_id(n)))
            }
            Some(MapNumbers::ToJava(numbers)) => numbers.get(n).map(|n| Tag::Int(*n)),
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
        settle(&mut c, Some(&MapNumbers::ToJava(HashMap::from([(-4_294_967_293, 7)]))), &mut lost);
        assert_eq!(
            c,
            snbt(
                r#"{Items: [{id: "minecraft:filled_map", components: {"minecraft:map_id": 7}}, {id: "minecraft:filled_map", components: {}}]}"#
            )
        );
        assert_eq!(lost.len(), 1);
        let mut c = snbt("{tag: {map_display_players: 1b, map_uuid: 16L}}");
        settle(&mut c, Some(&MapNumbers::ToBedrock(HashSet::from([3]))), &mut lost);
        assert_eq!(c, snbt("{tag: {map_display_players: 1b, map_uuid: 16L}}"));
        settle(&mut c, None, &mut lost);
        assert_eq!((c, lost.len()), (snbt("{tag: {}}"), 2));
        // A Java item of a Java world is none of its business.
        let mut c = snbt("{map: 4}");
        settle(&mut c, None, &mut lost);
        assert_eq!(c, snbt("{map: 4}"));
        assert_eq!((number_of(bedrock_id(9)), number_of(18), number_of(-4)), (Some(9), None, None));
    }
}
