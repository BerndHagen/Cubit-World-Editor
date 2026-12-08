//! Copy and paste on the small fixture world: chunk 0, 0 with chests
//! (facing north, each holding a diamond) at x 1 to 3, y 64, z 0, and chunk
//! -1, 0, all air; both store section 4 only (y 64 to 79).

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{TempDir, chunk_at, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::{Flavor, Tag};
use cubit_world::Dimension;
use cubit_world::stage::{Operation, Pattern, Progress, Selection, Stage};
use cubit_world::transform::{Mirror, Rotation, Transform};

fn staged(stage: &Stage, world: &Path, cx: i32) -> Chunk {
    match stage.staged_chunk(Dimension::Overworld, cx, 0).unwrap() {
        Some(nbt) => Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap(),
        None => chunk_at(world, cx),
    }
}

fn block(chunk: &Chunk, [x, y, z]: [i32; 3]) -> String {
    chunk
        .block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize)
        .map(ToString::to_string)
        .unwrap_or_default()
}

fn items(chunk: &Chunk, p: [i32; 3]) -> Option<Tag> {
    chunk.block_entity_at(p).and_then(|b| b.nbt().get("Items").cloned())
}

fn setup(name: &str) -> (TempDir, std::path::PathBuf, Stage) {
    let dir = TempDir::new(name);
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    (dir, world, stage)
}

/// The chests and the air around them: x 0 to 4, y 64 to 65, z 0 to 2.
fn chests(stage: &Stage) -> Arc<cubit_world::clipboard::Clipboard> {
    let sel = Selection::between([0, 64, 0], [4, 65, 2]);
    Arc::new(stage.copy(Dimension::Overworld, sel, &Progress::new()).unwrap())
}

#[test]
fn a_copy_holds_the_blocks_and_their_data() {
    let (_dir, _world, stage) = setup("copy");
    let clip = chests(&stage);
    assert_eq!(clip.size(), [5, 2, 3]);
    assert_eq!(
        clip.block([1, 0, 0]).unwrap().to_string(),
        "minecraft:chest[facing=north,type=single,waterlogged=false]"
    );
    assert_eq!(clip.block([0, 0, 0]).unwrap().name, "minecraft:air");
    assert_eq!(clip.block([5, 0, 0]), None);
    assert_eq!(clip.counts(), (3, 30));
    assert_eq!(clip.block_entity_count(), 3);
    // Above the stored section is no block of this chunk: nothing, which a paste leaves alone.
    let high = stage
        .copy(Dimension::Overworld, Selection::between([0, 79, 0], [0, 80, 0]), &Progress::new())
        .unwrap();
    assert_eq!(high.counts(), (0, 1));
    assert_eq!(high.block([0, 1, 0]), None);
}

#[test]
fn a_paste_places_blocks_with_their_data_and_undoes() {
    let (_dir, world, mut stage) = setup("paste");
    let clip = chests(&stage);
    let op = Operation::paste("Paste", Dimension::Overworld, [-9, 64, 5], clip, Transform::IDENTITY, true);
    let preview = stage.preview(&op).unwrap();
    let applied = stage.apply(&op).unwrap();
    assert_eq!((preview.blocks, applied.blocks), (3, 3), "only the chests differ from the air there");
    let c = staged(&stage, &world, -1);
    for x in [-8, -7, -6] {
        assert_eq!(block(&c, [x, 64, 5]), "minecraft:chest[facing=north,type=single,waterlogged=false]");
        let e = c.block_entity_at([x, 64, 5]).expect("the chest's data came along");
        assert_eq!(e.position(), Some([x, 64, 5]));
        assert_eq!(items(&c, [x, 64, 5]), items(&chunk_at(&world, 0), [x + 9, 64, 0]));
    }
    stage.undo().unwrap();
    assert_eq!(stage.staged_chunk(Dimension::Overworld, -1, 0).unwrap(), None);
}

#[test]
fn pasting_a_copy_onto_itself_changes_nothing() {
    let (_dir, _world, mut stage) = setup("paste-self");
    let clip = chests(&stage);
    let op = Operation::paste("Paste", Dimension::Overworld, [0, 64, 0], clip, Transform::IDENTITY, true);
    let s = stage.apply(&op).unwrap();
    assert_eq!((s.blocks, s.chunks), (0, 0));
    assert!(stage.history().is_empty());
}

#[test]
fn a_turned_paste_turns_positions_and_blocks() {
    let (_dir, world, mut stage) = setup("paste-turned");
    let clip = chests(&stage);
    // Turned clockwise the 5 x 3 footprint becomes 3 x 5: the row of chests
    // along x at z 0 (the north side) becomes a column along z at the east side.
    let turn = Transform::new(Rotation::Clockwise90, Mirror::None);
    let op = Operation::paste("Paste", Dimension::Overworld, [-16, 64, 4], clip.clone(), turn, true);
    assert_eq!(op.selection, Selection::between([-16, 64, 4], [-14, 65, 8]));
    stage.apply(&op).unwrap();
    let c = staged(&stage, &world, -1);
    for z in [5, 6, 7] {
        assert_eq!(
            block(&c, [-14, 64, z]),
            "minecraft:chest[facing=east,type=single,waterlogged=false]",
            "z {z}"
        );
        assert_eq!(c.block_entity_at([-14, 64, z]).and_then(|b| b.position()), Some([-14, 64, z]));
    }
    assert_eq!(block(&c, [-16, 64, 5]), "minecraft:air");
    // Mirrored north to south: the row moves to the south side, chests face south.
    let mirror = Transform::new(Rotation::None, Mirror::NorthSouth);
    stage
        .apply(&Operation::paste("Mirror", Dimension::Overworld, [-10, 64, 10], clip, mirror, true))
        .unwrap();
    let c = staged(&stage, &world, -1);
    assert_eq!(block(&c, [-9, 64, 12]), "minecraft:chest[facing=south,type=single,waterlogged=false]");
}

#[test]
fn without_air_a_paste_leaves_what_is_there() {
    let (_dir, world, mut stage) = setup("paste-air");
    let stone = |x0: i32, x1: i32| {
        Operation::fill(
            "Stone",
            Dimension::Overworld,
            Selection::between([x0, 64, 0], [x1, 65, 2]),
            Pattern::single(BlockState::new("minecraft:stone")),
            None,
        )
    };
    stage.apply(&stone(-16, -10)).unwrap();
    let clip = chests(&stage);
    let op = |air: bool| {
        Operation::paste("Paste", Dimension::Overworld, [-15, 64, 0], clip.clone(), Transform::IDENTITY, air)
    };
    stage.apply(&op(false)).unwrap();
    let c = staged(&stage, &world, -1);
    assert_eq!(block(&c, [-15, 64, 0]), "minecraft:stone", "the copy's air left the stone");
    assert_eq!(block(&c, [-14, 64, 0]).split('[').next().unwrap(), "minecraft:chest");
    stage.undo().unwrap();
    stage.apply(&op(true)).unwrap();
    assert_eq!(block(&staged(&stage, &world, -1), [-15, 64, 0]), "minecraft:air");
}

#[test]
fn a_cancelled_copy_stops() {
    let (_dir, _world, stage) = setup("copy-cancel");
    let p = Progress::new();
    p.cancel();
    assert!(matches!(
        stage.copy(Dimension::Overworld, Selection::between([-16, 64, 0], [15, 64, 0]), &p),
        Err(cubit_world::Error::Cancelled)
    ));
}

fn pos(c: &cubit_nbt::Compound) -> [f64; 3] {
    let l = c.get_list("Pos").unwrap();
    let v: Vec<f64> = l.iter().map(|t| if let Tag::Double(d) = t { *d } else { f64::NAN }).collect();
    [v[0], v[1], v[2]]
}

fn staged_entities(stage: &Stage, cx: i32) -> Vec<cubit_nbt::Compound> {
    let nbt = stage.staged_entities(Dimension::Overworld, cx, 0).unwrap().expect("staged");
    let chunk =
        cubit_chunk::EntityChunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0)
            .unwrap();
    chunk.entities().map(|e| e.nbt().clone()).collect()
}

/// The fixture with an armor stand on the middle chest's row and a pig outside the copied box.
fn with_entities(name: &str) -> (TempDir, std::path::PathBuf, Stage) {
    let dir = TempDir::new(name);
    let world = world(&dir.0);
    common::write_entities(
        &world,
        0,
        vec![
            common::entity("minecraft:armor_stand", [2.5, 65.0, 1.5], 180.0, 7),
            common::entity("minecraft:pig", [12.5, 64.0, 12.5], 0.0, 8),
        ],
    );
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    (dir, world, stage)
}

#[test]
fn entities_in_the_box_are_copied_pasted_turned_and_saved() {
    let (_dir, world, mut stage) = with_entities("entities-paste");
    let clip = chests(&stage);
    assert_eq!(clip.entity_count(), 1, "the armor stand; the pig is outside the box");
    let turn = Transform::new(Rotation::Clockwise90, Mirror::None);
    let op = Operation::paste("Paste", Dimension::Overworld, [-16, 64, 4], clip, turn, true);
    let preview = stage.preview(&op).unwrap();
    let applied = stage.apply(&op).unwrap();
    assert_eq!((preview.entities, applied.entities), (1, 1));
    let placed = staged_entities(&stage, -1);
    assert_eq!(placed.len(), 1);
    let stand = &placed[0];
    // In the 5 x 2 x 3 box at local (2.5, 1, 1.5); turned clockwise into a 3 x 2 x 5 box: (3 - 1.5, 1, 2.5).
    assert_eq!(pos(stand), [-16.0 + 1.5, 65.0, 4.0 + 2.5]);
    assert_ne!(stand.get("UUID"), Some(&Tag::IntArray(vec![7, 7, 7, 7])), "a copy is a new entity");
    let Some(Tag::List(r)) = stand.get("Rotation") else { panic!() };
    assert_eq!(r.iter().next(), Some(&Tag::Float(-90.0)), "facing north, turned to face east");
    // Chunk -1, 0 had no entity file: saving creates one.
    assert!(common::entities_at(&world, -1).is_none());
    common::apply(&world, stage.changes().unwrap());
    assert_eq!(common::entities_at(&world, -1).unwrap().len(), 1);
    assert_eq!(common::entities_at(&world, 0).unwrap().len(), 2, "the original stays");
}

#[test]
fn a_cut_removes_the_entities_in_the_box_and_undoes() {
    let (_dir, world, mut stage) = with_entities("entities-cut");
    let s = stage
        .apply(&Operation::cut("Cut", Dimension::Overworld, Selection::between([0, 64, 0], [4, 65, 2])))
        .unwrap();
    assert_eq!(s.entities, 1);
    let left = staged_entities(&stage, 0);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].get_str("id"), Some("minecraft:pig"));
    assert_eq!(block(&staged(&stage, &world, 0), [1, 64, 0]), "minecraft:air");
    stage.undo().unwrap();
    assert_eq!(stage.staged_entities(Dimension::Overworld, 0, 0).unwrap(), None);
    // Redone and saved: the world's file keeps only the pig.
    stage.redo().unwrap();
    common::apply(&world, stage.changes().unwrap());
    let saved = common::entities_at(&world, 0).unwrap();
    assert_eq!(saved.iter().map(|e| e.get_str("id").unwrap()).collect::<Vec<_>>(), ["minecraft:pig"]);
}
