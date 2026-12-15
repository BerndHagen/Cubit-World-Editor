//! Objects in a stage, on the fixture world: chests with a diamond at x 1
//! to 3, y 64, z 0 in chunk 0, 0; entities written for the test.

mod common;

use common::{TempDir, entities_at, entity, text, world, write_entities};
use cubit_nbt::Tag;
use cubit_session::Contents;
use cubit_world::Dimension;
use cubit_world::item_data::TextLine;
use cubit_world::objects::{ObjectEdit, ObjectKey, RemoveFilter, Slot, apply_edits};
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Progress, Selection, Stage};

const UUID: fn(i32) -> u128 = |n| {
    let w = u128::from(n.cast_unsigned());
    (w << 96) | (w << 64) | (w << 32) | w
};

fn area() -> Region {
    Region::Box(Selection::between([-16, 0, 0], [15, 100, 15]))
}

fn commit(world: &std::path::Path, stage: &Stage) {
    for c in stage.changes().unwrap() {
        match c.contents {
            Some(Contents::Bytes(b)) => {
                std::fs::create_dir_all(world.join(&c.path).parent().unwrap()).unwrap();
                std::fs::write(world.join(&c.path), b).unwrap();
            }
            None => std::fs::remove_file(world.join(&c.path)).unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn a_chest_is_listed_edited_and_undone() {
    let dir = TempDir::new("objects-chest");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let list = stage.objects(Dimension::Overworld, &area(), &Progress::new()).unwrap();
    let chests: Vec<_> = list.iter().filter(|o| o.id == "minecraft:chest").collect();
    assert_eq!(chests.len(), 3);
    assert!(chests.iter().all(|o| o.summary == "1 stack"), "{list:?}");

    let key = ObjectKey::Block([2, 64, 0]);
    let (mut data, dv) = stage.object(Dimension::Overworld, key, [2, 64, 0]).unwrap().unwrap();
    let edits = [
        ObjectEdit::Name(Some(TextLine::plain("Armory"))),
        ObjectEdit::SetItem { slot: Slot::Container(3), id: "minecraft:emerald".into(), count: 5 },
    ];
    apply_edits(&mut data, &edits, dv, stage.world_version()).unwrap();
    let summary = stage
        .apply(&Operation::set_object("Edit chest", Dimension::Overworld, key, [2, 64, 0], data))
        .unwrap();
    assert_eq!((summary.blocks, summary.chunks), (1, 1));
    let after = stage.objects(Dimension::Overworld, &area(), &Progress::new()).unwrap();
    let edited = after.iter().find(|o| o.key == key).unwrap();
    assert_eq!((edited.name.as_deref(), edited.summary.as_str()), (Some("Armory"), "2 stacks"));
    let other = |l: &[cubit_world::objects::ObjectInfo]| {
        l.iter().find(|o| o.key == ObjectKey::Block([1, 64, 0])).cloned()
    };
    assert_eq!(other(&after), other(&list), "the chest beside it as it was");

    stage.undo().unwrap();
    let undone = stage.objects(Dimension::Overworld, &area(), &Progress::new()).unwrap();
    assert_eq!(undone, list);
    // A kind cannot change: that is another block.
    let (mut data, _) = stage.object(Dimension::Overworld, key, [2, 64, 0]).unwrap().unwrap();
    data.insert("id", text("minecraft:barrel"));
    assert!(stage.apply(&Operation::set_object("Bad", Dimension::Overworld, key, [2, 64, 0], data)).is_err());
}

#[test]
fn an_entity_moves_into_another_chunk_and_removal_spares_the_named_and_pets() {
    let dir = TempDir::new("objects-entities");
    let world = world(&dir.0);
    let mut named = entity("minecraft:zombie", [5.5, 65.0, 5.5], 0.0, 2);
    named.insert("CustomName", text("Bob"));
    let mut wolf = entity("minecraft:wolf", [6.5, 65.0, 5.5], 0.0, 3);
    wolf.insert("Owner", Tag::IntArray(vec![9, 9, 9, 9]));
    write_entities(
        &world,
        0,
        vec![
            entity("minecraft:zombie", [4.5, 65.0, 5.5], 0.0, 1),
            named,
            wolf,
            entity("minecraft:armor_stand", [7.5, 65.0, 5.5], 0.0, 4),
            entity("minecraft:zombie", [8.5, 65.0, 5.5], 0.0, 5),
        ],
    );
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let ents = stage
        .objects(Dimension::Overworld, &area(), &Progress::new())
        .unwrap()
        .into_iter()
        .filter(|o| matches!(o.key, ObjectKey::Entity(_)))
        .count();
    assert_eq!(ents, 5);

    // Zombie 1 moves to x -3.5: chunk -1, 0, which has no entity file yet.
    let key = ObjectKey::Entity(UUID(1));
    let (mut data, dv) = stage.object(Dimension::Overworld, key, [4, 65, 5]).unwrap().unwrap();
    apply_edits(
        &mut data,
        &[ObjectEdit::Position([-3.5, 66.0, 5.5]), ObjectEdit::Name(Some(TextLine::plain("Moved")))],
        dv,
        stage.world_version(),
    )
    .unwrap();
    let s = stage
        .apply(&Operation::set_object("Move zombie", Dimension::Overworld, key, [4, 65, 5], data))
        .unwrap();
    assert_eq!((s.entities, s.chunks), (1, 2));
    assert!(stage.object(Dimension::Overworld, key, [-4, 66, 5]).unwrap().is_some());

    // Removing with the defaults: the plain zombie, not Bob, the wolf, the stand, nor Moved (named now).
    let counts = stage
        .removal_counts(Dimension::Overworld, &area(), &RemoveFilter::default(), &Progress::new())
        .unwrap();
    assert_eq!(counts.into_iter().collect::<Vec<_>>(), [("minecraft:zombie".to_owned(), 1)]);
    let op = Operation::remove_entities("Remove mobs", Dimension::Overworld, area(), RemoveFilter::default())
        .unwrap();
    assert_eq!(stage.apply(&op).unwrap().entities, 1);
    commit(&world, &stage);
    let ids = |cx| {
        entities_at(&world, cx)
            .unwrap_or_default()
            .iter()
            .map(|e| e.get_str("id").unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(0),
        ["minecraft:zombie", "minecraft:wolf", "minecraft:armor_stand"],
        "Bob, the wolf and the stand stay, in order"
    );
    assert_eq!(ids(-1), ["minecraft:zombie"], "Moved, in its new chunk");
    let moved = &entities_at(&world, -1).unwrap()[0];
    assert_eq!(moved.get("CustomName"), Some(&Tag::String("Moved".into())));
}
