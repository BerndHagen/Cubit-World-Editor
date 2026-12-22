//! Region operations on the small fixture world: shapes, box sides, lines,
//! overlays and moves. Chunk 0, 0 has chests at x 1 to 3, y 64, z 0, and
//! chunk -1, 0 is all air; both store section 4 only (y 64 to 79).

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{TempDir, chunk_at, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::Flavor;
use cubit_world::Dimension;
use cubit_world::expr::Expr;
use cubit_world::formula::{Formula, Frame, Origin, Revolution};
use cubit_world::hull::Hull;
use cubit_world::region::{Inscribed, Region};
use cubit_world::shape::{LineStyle, Shape, ShapeKind, Shell, line};
use cubit_world::stage::{Mask, Operation, Pattern, Progress, Selection, Stage};
use cubit_world::transform::{Mirror, Rotation, Transform};

fn setup(name: &str) -> (TempDir, std::path::PathBuf, Stage) {
    let dir = TempDir::new(name);
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    (dir, world, stage)
}

fn staged(stage: &Stage, world: &Path, cx: i32) -> Chunk {
    match stage.staged_chunk(Dimension::Overworld, cx, 0).unwrap() {
        Some(nbt) => Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap(),
        None => chunk_at(world, cx),
    }
}

fn name(chunk: &Chunk, [x, y, z]: [i32; 3]) -> String {
    chunk
        .block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize)
        .map(|b| b.name.clone())
        .unwrap_or_default()
}

fn single(id: &str) -> Pattern {
    Pattern::single(BlockState::new(id))
}

fn fill(stage: &mut Stage, region: Region, id: &str) -> u64 {
    stage
        .apply(&Operation::fill_region("Fill", Dimension::Overworld, region, single(id), None).unwrap())
        .unwrap()
        .blocks
}

#[test]
fn shapes_fill_exactly_their_blocks() {
    let (_dir, world, mut stage) = setup("regions-shapes");
    let sphere = Shape { kind: ShapeKind::Ellipsoid { radius: [2.0; 3] }, at: [8, 70, 8], hollow: false };
    assert_eq!(fill(&mut stage, Region::Shape(sphere), "minecraft:stone"), 81);
    // Hollow, a block further out, around the first: only its shell changes.
    let shell = Shape { kind: ShapeKind::Ellipsoid { radius: [3.0; 3] }, hollow: true, ..sphere };
    let shell_blocks = fill(&mut stage, Region::Shape(shell), "minecraft:glass");
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [8, 70, 8]), "minecraft:stone", "the inside is left alone");
    assert_eq!(name(&c, [11, 70, 8]), "minecraft:glass");
    // The shell lies wholly outside the first sphere, so each of its blocks changes.
    let b = shell.bounds().unwrap();
    let expected = (b.min[1]..=b.max[1])
        .flat_map(|y| (b.min[2]..=b.max[2]).flat_map(move |z| (b.min[0]..=b.max[0]).map(move |x| [x, y, z])))
        .filter(|p| shell.contains(*p))
        .count();
    assert_eq!(shell_blocks, expected as u64);
    // A pyramid across the chunk border: 25 + 9 + 1 blocks in two chunks.
    let pyramid = Shape { kind: ShapeKind::Pyramid { size: 3 }, at: [0, 74, 12], hollow: false };
    let s = stage
        .apply(
            &Operation::fill_region(
                "Pyramid",
                Dimension::Overworld,
                Region::Shape(pyramid),
                single("minecraft:sandstone"),
                None,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!((s.blocks, s.chunks), (35, 2));
    assert_eq!(name(&staged(&stage, &world, -1), [-2, 74, 14]), "minecraft:sandstone");
}

#[test]
fn walls_faces_and_lines() {
    let (_dir, world, mut stage) = setup("regions-sides");
    let s = Selection::between([2, 66, 2], [6, 69, 6]);
    assert_eq!(
        fill(
            &mut stage,
            Region::Shell(Shell { selection: s, faces: false, thickness: 1 }),
            "minecraft:bricks"
        ),
        64
    );
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [4, 66, 4]), "minecraft:air", "walls have no floor");
    let floor_and_roof = fill(
        &mut stage,
        Region::Shell(Shell { selection: s, faces: true, thickness: 1 }),
        "minecraft:bricks",
    );
    assert_eq!(floor_and_roof, 18, "the walls are there already: the 9 inside blocks of floor and ceiling");
    let l = line(&[[-6, 72, 1], [6, 76, 9]], 0.0, LineStyle::default()).unwrap();
    let n = l.len() as u64;
    let s = stage
        .apply(
            &Operation::fill_region(
                "Line",
                Dimension::Overworld,
                Region::Blocks(Arc::new(l)),
                single("minecraft:stone"),
                None,
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!((s.blocks, s.chunks), (n, 2));
    assert_eq!(n, 13, "12 steps along x, both ends");
}

#[test]
fn an_overlay_lays_layers_on_the_surface() {
    let (_dir, world, mut stage) = setup("regions-overlay");
    fill(&mut stage, Region::Box(Selection::between([0, 66, 0], [7, 66, 7])), "minecraft:grass_block");
    fill(&mut stage, Region::Box(Selection::between([4, 67, 4], [4, 70, 4])), "minecraft:oak_log");
    let region = Region::Box(Selection::between([0, 64, 0], [7, 72, 7]));
    let op = Operation::overlay(
        "Snow",
        Dimension::Overworld,
        region.clone(),
        single("minecraft:snow_block"),
        2,
        None,
    )
    .unwrap();
    assert_eq!(op.selection.max[1], 74, "two layers may rise above the region");
    let s = stage.preview(&op).unwrap();
    assert_eq!(s.blocks, 64 * 2);
    // Only where the surface is grass: not on the log.
    let grass = Mask::new(vec![BlockState::new("minecraft:grass_block")]);
    let op = Operation::overlay(
        "Snow on grass",
        Dimension::Overworld,
        region,
        single("minecraft:snow_block"),
        1,
        Some(grass),
    )
    .unwrap();
    assert_eq!(stage.apply(&op).unwrap().blocks, 63);
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [0, 67, 0]), "minecraft:snow_block");
    assert_eq!(name(&c, [4, 71, 4]), "minecraft:air", "the log is not grass");
    assert_eq!(name(&c, [1, 65, 0]), "minecraft:air", "under the grass nothing changes");
}

#[test]
fn a_move_takes_blocks_and_their_data_and_leaves_air() {
    let (_dir, world, mut stage) = setup("regions-move");
    let from = Region::Box(Selection::between([1, 64, 0], [3, 64, 0]));
    let copy = |stage: &Stage, region: &Region| {
        Arc::new(stage.copy_region(Dimension::Overworld, region, &Progress::new()).unwrap())
    };
    // One block east: the copy lands half on itself.
    let op = Operation::move_region(
        "Move",
        Dimension::Overworld,
        from.clone(),
        copy(&stage, &from),
        [1, 0, 0],
        true,
        single("minecraft:air"),
    )
    .unwrap();
    assert_eq!(op.selection, Selection::between([1, 64, 0], [4, 64, 0]));
    stage.apply(&op).unwrap();
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [1, 64, 0]), "minecraft:air");
    for x in 2..=4 {
        assert_eq!(name(&c, [x, 64, 0]), "minecraft:chest", "x {x}");
        assert!(c.block_entity_at([x, 64, 0]).is_some(), "x {x} has its data");
    }
    assert!(c.block_entity_at([1, 64, 0]).is_none(), "nothing is left where it came from");
    // Far into the other chunk, leaving glass; then undone.
    let from = Region::Box(Selection::between([2, 64, 0], [4, 64, 0]));
    let op = Operation::move_region(
        "Away",
        Dimension::Overworld,
        from.clone(),
        copy(&stage, &from),
        [-12, 3, 5],
        true,
        single("minecraft:glass"),
    )
    .unwrap();
    let s = stage.apply(&op).unwrap();
    assert_eq!((s.blocks, s.chunks), (6, 2));
    assert!(s.removed.is_empty(), "chests moved into another chunk are not removed: {:?}", s.removed);
    assert_eq!(name(&staged(&stage, &world, -1), [-10, 67, 5]), "minecraft:chest");
    assert!(staged(&stage, &world, -1).block_entity_at([-10, 67, 5]).is_some());
    assert_eq!(name(&staged(&stage, &world, 0), [3, 64, 0]), "minecraft:glass");
    stage.undo().unwrap();
    assert_eq!(name(&staged(&stage, &world, 0), [3, 64, 0]), "minecraft:chest");
    assert_eq!(name(&staged(&stage, &world, -1), [-10, 67, 5]), "minecraft:air");
}

#[test]
fn the_height_range_is_the_sections_that_hold_blocks() {
    let (_dir, _world, stage) = setup("regions-height");
    // The fixture's chunks store section 4 only.
    assert_eq!(stage.height_range(Dimension::Overworld, 5, 5).unwrap(), Some((64, 79)));
    assert_eq!(stage.height_range(Dimension::Overworld, -3, 9).unwrap(), Some((64, 79)));
    assert_eq!(stage.height_range(Dimension::Overworld, 100, 100).unwrap(), None, "not generated");
}

#[test]
fn biomes_are_set_by_cell_and_replaced_only_where_named() {
    let (_dir, world, mut stage) = setup("regions-biomes");
    let biome = |stage: &Stage, cx: i32, p: [i32; 3]| {
        staged(stage, &world, cx)
            .biome(p[0].rem_euclid(16) as usize, p[1], p[2].rem_euclid(16) as usize)
            .map(str::to_owned)
    };
    // Two blocks reach two cells: 4 to 7 and 8 to 11 along x.
    let op = Operation::set_biome(
        "Desert",
        Dimension::Overworld,
        Region::Box(Selection::between([7, 70, 2], [8, 70, 2])),
        "desert",
        None,
    )
    .unwrap();
    let s = stage.apply(&op).unwrap();
    assert_eq!((s.biomes, s.blocks, s.chunks), (2, 0, 1));
    assert_eq!(biome(&stage, 0, [4, 68, 0]).as_deref(), Some("minecraft:desert"), "the whole cell");
    assert_eq!(biome(&stage, 0, [12, 70, 2]).as_deref(), Some("minecraft:plains"));
    // Replace only plains, over both chunks: the desert cells stay.
    let wide = Region::Box(Selection::between([-16, 64, 0], [15, 79, 15]));
    let op =
        Operation::set_biome("Snow", Dimension::Overworld, wide, "snowy_plains", Some(vec!["plains".into()]))
            .unwrap();
    let s = stage.apply(&op).unwrap();
    assert_eq!(
        (s.biomes, s.chunks),
        (2 * 64 - 2, 2),
        "64 cells a section, two chunks, less the two desert ones"
    );
    assert_eq!(biome(&stage, 0, [5, 70, 2]).as_deref(), Some("minecraft:desert"));
    assert_eq!(biome(&stage, -1, [-3, 79, 15]).as_deref(), Some("minecraft:snowy_plains"));
    // A biome the version does not have is refused; a data pack's is not.
    let mountains = Operation::set_biome(
        "No",
        Dimension::Overworld,
        Region::Box(Selection::between([0, 64, 0], [0, 64, 0])),
        "mountains",
        None,
    )
    .unwrap();
    assert!(stage.preview(&mountains).is_err(), "renamed windswept_hills in 1.18");
    let custom = Operation::set_biome(
        "Pack",
        Dimension::Overworld,
        Region::Box(Selection::between([0, 64, 0], [0, 64, 0])),
        "mypack:glade",
        None,
    )
    .unwrap();
    assert_eq!(stage.preview(&custom).unwrap().biomes, 1);
    stage.undo().unwrap();
    assert_eq!(biome(&stage, -1, [-3, 79, 15]).as_deref(), Some("minecraft:plains"), "undone");
}

/// Every block of a region within its bounds.
fn blocks_of(region: &Region) -> Vec<[i32; 3]> {
    let b = region.bounds().unwrap();
    let mut out = Vec::new();
    for y in b.min[1]..=b.max[1] {
        for z in b.min[2]..=b.max[2] {
            out.extend((b.min[0]..=b.max[0]).map(|x| [x, y, z]).filter(|p| region.contains(*p)));
        }
    }
    out
}

#[test]
fn forms_inscribed_in_a_box_are_worldedits_of_that_radius() {
    let at = [-40, 70, 13];
    let around = |r: [i32; 3]| {
        Selection::between(
            [at[0] - r[0], at[1] - r[1], at[2] - r[2]],
            [at[0] + r[0], at[1] + r[1], at[2] + r[2]],
        )
    };
    for r in [[0, 0, 0], [3, 3, 3], [12, 5, 7], [1, 20, 2]] {
        let radius = r.map(f64::from);
        let shape = Shape { kind: ShapeKind::Ellipsoid { radius }, at, hollow: false };
        let form = Region::Inscribed(around(r), Inscribed::Ellipsoid);
        assert_eq!(blocks_of(&form), blocks_of(&Region::Shape(shape)), "ellipsoid {r:?}");
        let kind = ShapeKind::Cylinder { radius: [radius[0], radius[2]], height: 2 * r[1] + 1 };
        let shape = Shape { kind, at: [at[0], at[1] - r[1], at[2]], hollow: false };
        let form = Region::Inscribed(around(r), Inscribed::Cylinder);
        assert_eq!(blocks_of(&form), blocks_of(&Region::Shape(shape)), "cylinder {r:?}");
    }
    // A box of an even length has its centre between two blocks: the form is the same on both sides.
    let even = Region::Inscribed(Selection::between([0, 0, 0], [5, 3, 5]), Inscribed::Ellipsoid);
    let blocks = blocks_of(&even);
    assert!(blocks.contains(&[0, 1, 2]) && !blocks.contains(&[0, 0, 0]));
    assert!(blocks.iter().all(|[x, y, z]| even.contains([5 - x, 3 - y, 5 - z])));
}

#[test]
fn several_regions_at_once_change_each_block_once() {
    let (_dir, world, mut stage) = setup("regions-union");
    let cube = |a: [i32; 3], b: [i32; 3]| Region::Box(Selection::between(a, b));
    let hull = Hull::around(&[[-8, 70, 4], [-4, 70, 4], [-8, 74, 4], [-8, 70, 8]]).unwrap();
    let union = Region::Union(vec![
        cube([2, 70, 2], [4, 72, 4]),
        // Two blocks of it are in the first.
        cube([4, 72, 3], [6, 72, 4]),
        Region::Convex(Arc::new(hull)),
    ]);
    assert_eq!(union.bounds(), Some(Selection { min: [-8, 70, 2], max: [6, 74, 8] }));
    assert_eq!(fill(&mut stage, union.clone(), "minecraft:stone"), 27 + 6 - 2 + 35);
    let (c, west) = (staged(&stage, &world, 0), staged(&stage, &world, -1));
    assert_eq!(name(&c, [6, 72, 3]), "minecraft:stone");
    assert_ne!(name(&c, [5, 70, 3]), "minecraft:stone", "between the parts stays");
    assert_eq!(name(&west, [-7, 71, 5]), "minecraft:stone");
    assert!(union.reaches_chunk(-1, 0) && union.reaches_chunk(0, 0) && !union.reaches_chunk(0, 1));
    assert!(Region::Union(Vec::new()).bounds().is_none());
}

#[test]
fn a_formula_takes_its_blocks_of_a_region() {
    let (_dir, world, mut stage) = setup("regions-formula");
    let s = Selection::between([2, 66, 2], [12, 76, 12]);
    let formula = |text: &str, origin, hollow| {
        let f = Formula::new(Expr::parse(text).unwrap(), Frame::over(&s, origin), hollow);
        Region::Formula(f, Box::new(Region::Box(s)))
    };
    // x, y and z run from -1 to 1: the ball that touches the sides, in blocks of 5.
    let ball = formula("x*x + y*y + z*z <= 1", Origin::Scaled, false);
    let want = blocks_of(&Region::Box(s))
        .into_iter()
        .filter(|[x, y, z]| (x - 7).pow(2) + (y - 71).pow(2) + (z - 7).pow(2) <= 25)
        .count();
    assert_eq!(fill(&mut stage, ball, "minecraft:stone"), want as u64);
    assert_eq!(name(&staged(&stage, &world, 0), [7, 76, 7]), "minecraft:stone");
    // Cut off by the selection a hollow shape stays open there.
    let floor = formula("y < 70", Origin::World, true);
    assert_eq!(blocks_of(&floor).len(), 121, "only the top, as the formula goes on below and beside");
}

#[test]
fn a_deformation_takes_blocks_from_where_it_says_with_their_data() {
    let (_dir, world, mut stage) = setup("regions-deform");
    let d = Dimension::Overworld;
    // Chests at x 1 to 3, y 64, z 0. Each block from 4 to the west, across the chunk border.
    let s = Selection::between([-6, 64, 0], [6, 65, 0]);
    let shift = |text: &str| {
        Operation::deform("Deform", d, Region::Box(s), Expr::parse(text).unwrap(), Origin::World).unwrap()
    };
    let before = staged(&stage, &world, 0).block_entities().count();
    let said = stage.preview(&shift("x += 4")).unwrap();
    let done = stage.apply(&shift("x += 4")).unwrap();
    assert_eq!((said.blocks, done.blocks), (done.blocks, 6), "three chests come, three go");
    assert!(done.removed.is_empty(), "{:?}", done.removed);
    let (west, c) = (staged(&stage, &world, -1), staged(&stage, &world, 0));
    for x in [-3, -2, -1] {
        assert_eq!(name(&west, [x, 64, 0]), "minecraft:chest");
    }
    assert_eq!(name(&c, [1, 64, 0]), "minecraft:air");
    assert_eq!(west.block_entities().count(), before);
    assert_eq!(c.block_entities().count(), 0);
    // Nothing that has no place to come from changes.
    assert_eq!(stage.preview(&shift("x = sqrt(0-1)")).unwrap().blocks, 0);
}

#[test]
fn a_formula_looks_at_the_world_and_chooses_its_blocks() {
    let (_dir, world, mut stage) = setup("regions-formula-world");
    let s = Selection::between([-4, 63, 0], [4, 65, 0]);
    let made = |text: &str, hollow| {
        let f = Formula::new(Expr::parse_shape(text).unwrap(), Frame::over(&s, Origin::World), hollow);
        Region::Formula(f, Box::new(Region::Box(s)))
    };
    // Wool above the three chests (54) at x 1 to 3, its colour counting up to the east.
    let on_chests = made("type = 35; data = x; queryRel(0, -1, 0, 54, -1)", false);
    assert!(on_chests.asks());
    let op = Operation::fill_region(
        "Wool",
        Dimension::Overworld,
        on_chests,
        Pattern::single("minecraft:stone".parse().unwrap()),
        None,
    )
    .unwrap();
    let said = stage.preview(&op).unwrap();
    assert_eq!((said.blocks, stage.apply(&op).unwrap().blocks), (3, 3));
    let c = staged(&stage, &world, 0);
    let wool = [1, 2, 3].map(|x| name(&c, [x, 65, 0]));
    assert_eq!(wool, ["minecraft:orange_wool", "minecraft:magenta_wool", "minecraft:light_blue_wool"]);
    // Read across the chunk border, and only looking: the pattern's block.
    let beside = made("queryAbs(x + 5, y, z, 54, -1) > 0", false);
    assert_eq!(fill(&mut stage, beside, "minecraft:gold_block"), 3);
    assert_eq!(name(&staged(&stage, &world, -1), [-4, 64, 0]), "minecraft:gold_block");
    // A number no block has leaves the pattern's; the block about to be set is told.
    let kept = made("y == 65 && x > 0 && type == 1 && data == 3 ? type = 254 : 0", false);
    assert_eq!(fill(&mut stage, kept, "minecraft:diorite"), 4);
    assert_eq!(name(&staged(&stage, &world, 0), [4, 65, 0]), "minecraft:diorite");
}

#[test]
fn a_deformation_takes_a_copy_with_its_data() {
    let (_dir, world, mut stage) = setup("regions-deform-copy");
    let d = Dimension::Overworld;
    // The three chests and the block to the west of them, laid over a box twice as long.
    let from = Region::Box(Selection::between([0, 64, 0], [3, 64, 0]));
    let copy = Arc::new(stage.copy_region(d, &from, &Progress::new()).unwrap());
    let to = Region::Box(Selection::between([0, 70, 0], [7, 70, 0]));
    let deform = |text: &str, origin| {
        Operation::deform("Deform", d, to.clone(), Expr::parse(text).unwrap(), origin)
            .unwrap()
            .taking_from(copy.clone(), origin)
    };
    stage.apply(&deform("x = x", Origin::Scaled)).unwrap();
    let c = staged(&stage, &world, 0);
    let chests = (0..8).filter(|x| name(&c, [*x, 70, 0]) == "minecraft:chest").count();
    assert_eq!(chests, 6, "each block twice as long");
    assert_eq!(c.block_entities().count(), 3 + 6, "with their data");
    stage.undo().unwrap();
    // The world's coordinates are those of where it was copied.
    stage.apply(&deform("y = 64", Origin::World)).unwrap();
    let c = staged(&stage, &world, 0);
    let row: Vec<bool> = (0..8).map(|x| name(&c, [x, 70, 0]) == "minecraft:chest").collect();
    assert_eq!(row, [false, true, true, true, false, false, false, false]);
}

#[test]
fn a_revolution_repeats_a_region_around_its_axis() {
    let (_dir, world, mut stage) = setup("regions-revolve");
    let d = Dimension::Overworld;
    let stairs = Pattern::single("minecraft:oak_stairs[facing=north]".parse().unwrap());
    let one = Selection::between([8, 70, 4], [8, 70, 4]);
    stage.apply(&Operation::fill("Stairs", d, one, stairs, None)).unwrap();
    let turn = |count| Revolution { count, axis: [8.0, 8.0] };
    let from = Region::Box(Selection::between([7, 70, 3], [9, 70, 5]));
    let op = Operation::revolve("Revolve", d, from.clone(), turn(4)).unwrap();
    assert_eq!(stage.apply(&op).unwrap().blocks, 3);
    let c = staged(&stage, &world, 0);
    let facing = |c: &Chunk, [x, y, z]: [i32; 3]| {
        let at = |v: i32| usize::try_from(v).unwrap();
        c.block(at(x), y, at(z)).and_then(|b| b.property("facing").map(str::to_owned))
    };
    assert_eq!(facing(&c, [12, 70, 8]).as_deref(), Some("east"));
    assert_eq!(facing(&c, [8, 70, 12]).as_deref(), Some("south"));
    assert_eq!(facing(&c, [4, 70, 8]).as_deref(), Some("west"));
    // Five: odd angles, each copy there all the same.
    stage.undo().unwrap();
    let op = Operation::revolve("Revolve", d, from.clone(), turn(5)).unwrap();
    assert!(stage.apply(&op).unwrap().blocks >= 4);
    assert!(Operation::revolve("Revolve", d, from, turn(1)).is_none());
}

#[test]
fn a_paste_sets_the_copys_biomes_only_where_asked() {
    let (_dir, world, mut stage) = setup("regions-biomes-paste");
    let over = Dimension::Overworld;
    let desert = Region::Box(Selection::between([4, 64, 0], [7, 67, 3]));
    stage.apply(&Operation::set_biome("Desert", over, desert, "desert", None).unwrap()).unwrap();
    // Two cells side by side, the desert to the west; turned a quarter it lies to the north.
    let region = Region::Box(Selection::between([4, 64, 0], [11, 67, 3]));
    let plain = Arc::new(stage.copy_region(over, &region, &Progress::new()).unwrap());
    let clip = Arc::new(stage.copy_with_biomes(over, &region, &Progress::new()).unwrap());
    assert!(!plain.has_biomes() && clip.has_biomes());
    assert_eq!(clip.biome([3, 3, 3]), Some("minecraft:desert"));
    assert_eq!(clip.biome([4, 0, 0]), Some("minecraft:plains"));
    let turn = Transform::new(Rotation::from_quarters(1), Mirror::None);
    let paste = |clip: &Arc<_>| Operation::paste("Paste", over, [-16, 68, 8], Arc::clone(clip), turn, false);
    assert_eq!(stage.preview(&paste(&clip)).unwrap().biomes, 0, "not asked for");
    assert_eq!(stage.preview(&paste(&plain).with_biomes(true)).unwrap().biomes, 0, "none copied");
    // The copy's air is left out; its biome is not.
    assert_eq!(stage.apply(&paste(&clip).with_biomes(true)).unwrap().biomes, 1);
    let chunk = staged(&stage, &world, -1);
    assert_eq!(chunk.biome(0, 68, 8), Some("minecraft:desert"));
    assert_eq!(chunk.biome(0, 68, 12), Some("minecraft:plains"));
    // A move takes them along.
    let by = [-20, 8, 0];
    let op = Operation::move_region(
        "Move",
        over,
        region,
        clip,
        by,
        true,
        Pattern::single(BlockState::new("minecraft:air")),
    );
    assert_eq!(stage.apply(&op.unwrap().with_biomes(true)).unwrap().biomes, 1);
    assert_eq!(staged(&stage, &world, -1).biome(0, 72, 0), Some("minecraft:desert"));
}
