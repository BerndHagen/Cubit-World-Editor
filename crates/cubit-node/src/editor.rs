//! Staged editing for the app: a world's [`Stage`] behind Node-API. Every
//! call runs on a worker thread; one stage lock keeps them in order. The
//! step running can be followed and, for an operation or a preview,
//! stopped: see [`Editor::progress`] and [`Editor::cancel`].

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cubit_bedrock::states::Owner;
use cubit_chunk::BlockState;
use cubit_session::{BackupStore, CommitStep, Session};
use cubit_world::Dimension;
use cubit_world::clipboard::{Clipboard, Translation};
use cubit_world::expr::Expr;
use cubit_world::formula::{Formula, Frame, Origin, REVOLVE_MAX, Revolution};
use cubit_world::hull::{HULL_POINTS, Hull};
use cubit_world::mask::Named;
use cubit_world::region::{BrushShape, Edge, Inscribed, Region, fitted_outline, prism_outline};
use cubit_world::shape::{LineStyle, SHAPE_MAX, Shape, ShapeKind, Shell, line};
use cubit_world::stage::{
    BackupCopy, ChunkKey, FluidAction, Fluids, Hole, Mask, OVERLAY_MAX, Operation, Pattern, Progress,
    Selection, Stage, Summary,
};
use cubit_world::structure;
use cubit_world::transform::{Mirror, Rotation, Transform};
use napi::bindgen_prelude::*;
use napi_derive::napi;

fn error(e: impl std::fmt::Display) -> Error {
    Error::new(Status::GenericFailure, e.to_string())
}

pub(crate) fn to_f64(n: u64) -> f64 {
    // Counts stay far below 2^53.
    #[allow(clippy::cast_precision_loss)]
    let v = n as f64;
    v
}

/// A block of a pattern and its weight.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PatternEntry {
    /// Such as `stone_bricks` or `oak_stairs[facing=east]`.
    pub block: String,
    pub weight: u32,
}

/// A fill: the blocks of a box set to a pattern, only where the mask matches
/// when there is one.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditOperation {
    /// Shown in the history.
    pub name: String,
    /// `overworld`, `nether` or `end`.
    pub dimension: String,
    /// One corner of the box, x, y, z; both corners are included.
    pub from: Vec<i32>,
    pub to: Vec<i32>,
    pub pattern: Vec<PatternEntry>,
    /// Blocks to change, such as `stone` or `oak_log[axis=y]`; every block without.
    pub mask: Option<Vec<String>>,
    /// The blocks to fill when not the box from `from` to `to`.
    pub region: Option<RegionSpec>,
}

/// A region as the app gives it: `box` (from, to), `prism` (points as x, z
/// pairs, min y, max y), `brush` (points as x, y, z triples, radius, shape
/// `sphere`, `cylinder` with height, or `cube`), `wand` (the blocks the last
/// magic wand selected), `shell` (the box from, to: its walls, or with
/// `faces` all six sides, `thickness` deep), `shape` (shape `ellipsoid` with
/// three radii, `cylinder` or `cone` with two radii and levels, `pyramid`
/// with levels; at from; `hollow`) or `line` (points as x, y, z triples,
/// `radius` thick, 0 for one block; `curved`, `hollow`).
#[napi(object)]
#[derive(Clone, Debug)]
pub struct RegionSpec {
    pub kind: String,
    pub from: Option<Vec<i32>>,
    pub to: Option<Vec<i32>>,
    pub points: Option<Vec<i32>>,
    pub min_y: Option<i32>,
    pub max_y: Option<i32>,
    pub radius: Option<f64>,
    pub shape: Option<String>,
    pub height: Option<u32>,
    pub faces: Option<bool>,
    pub thickness: Option<u32>,
    /// A shape's radii: x, y, z for an ellipsoid, x, z for a cylinder or cone.
    pub radii: Option<Vec<f64>>,
    /// A cylinder's or cone's height, a pyramid's size; negative goes down.
    pub levels: Option<i32>,
    /// A shape's or a thick line's outside only.
    pub hollow: Option<bool>,
    /// A line through its points as a smooth curve, not straight segments.
    pub curved: Option<bool>,
    /// The regions a `union` is made of, none of them a union; the one a
    /// `formula` takes its blocks of.
    pub parts: Option<Vec<RegionSpec>>,
    /// A formula: WorldEdit's expression, above 0 for its blocks.
    pub expression: Option<String>,
    /// What a formula's x, y and z are: `scaled`, `center` or `world`.
    pub origin: Option<String>,
}

/// One property of a block: its value, and every value it takes.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct BlockProperty {
    pub name: String,
    pub value: String,
    pub values: Vec<String>,
}

/// A block and its properties, for an inspector to change them one by one.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct BlockStateView {
    pub id: String,
    pub properties: Vec<BlockProperty>,
}

/// The hole a magic wand selects the air of, from a block of air at its top.
#[napi(object)]
#[derive(Clone, Copy, Debug)]
pub struct HoleSpec {
    /// How far from the start, 0 to 64.
    pub radius: u32,
    /// How many levels down, the start's own the first.
    pub depth: u32,
    /// Every way below the start's level, not only straight down from it.
    pub around: bool,
}

/// What a magic wand selected.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct WandSelection {
    pub blocks: f64,
    /// False when it stopped at the limit before every joined block.
    pub complete: bool,
    pub from: Vec<i32>,
    pub to: Vec<i32>,
    /// The selection's outline, nine numbers an edge: from x y z and to
    /// x y z (block corners), then which way is out of the blocks (-1, 0
    /// or 1 per axis); absent when it would take too many.
    pub outline: Option<Vec<i32>>,
    /// 1 when the outline is the blocks'; else the side of the cells it is
    /// drawn in (2, 4 ... 64), because the blocks' own would take too many
    /// segments.
    pub outline_step: u32,
    /// Stopped by [`Editor::cancel`]; nothing was selected and the last
    /// selection is kept. The other fields are then empty.
    pub cancelled: bool,
}

/// Ground smoothing over a region.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct SmoothOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub iterations: u32,
    /// The blocks that count as ground; every block but air without.
    pub mask: Option<Vec<String>>,
}

/// A kind of tree: its id, its name, and the block its crown is of.
#[napi(object)]
#[derive(Debug)]
pub struct TreeKind {
    pub id: String,
    pub name: String,
    pub crown: String,
}

/// A kind of the game's natural features: its id, its name, the group a list
/// shows it in, and the block it is known by.
#[napi(object)]
#[derive(Debug)]
pub struct FeatureKind {
    pub id: String,
    pub name: String,
    pub group: String,
    pub block: String,
}

/// A terrain brush over a region: `kind` `morph` (with the four numbers),
/// `raise`, `lower`, `gravity`, `snow` (with `stack`), `thaw`, `green` (with
/// `coarse`), `flora` (with `density`), `forest` (with
/// `trees`, `density` and `seed`), `tree` (one, with `trees` and `seed`),
/// `features` and `feature` (the same, with `features`), `flood` (the blocks
/// joined to the region's first, `radius` far, set to the pattern), `splatter` (with the
/// pattern, `decay`, `seed`, the stroke's `points` and `radius`) or
/// `heightmap` (with the picture and its settings, `centre` and `size`).
#[napi(object)]
#[allow(missing_debug_implementations)] // Its picture is a Buffer, which has none.
pub struct BrushOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub kind: String,
    pub erode_faces: Option<u32>,
    pub erode_passes: Option<u32>,
    pub dilate_faces: Option<u32>,
    pub dilate_passes: Option<u32>,
    pub stack: Option<bool>,
    /// Green: coarse dirt turns to grass too.
    pub coarse: Option<bool>,
    /// Flora and forest: the share of columns that get a plant or a tree, 0 to 100.
    pub density: Option<u32>,
    /// Forest and tree: the kinds of tree, by the ids `tree_kinds` gives.
    pub trees: Option<Vec<String>>,
    /// The kinds of natural feature, by the ids `feature_kinds` gives.
    pub features: Option<Vec<String>>,
    pub pattern: Option<Vec<PatternEntry>>,
    /// Splatter's decay, 0 to 10.
    pub decay: Option<u32>,
    /// Splatter's draws: the same seed gives the same blocks.
    pub seed: Option<f64>,
    /// Splatter's stroke, as x, y, z triples.
    pub points: Option<Vec<i32>>,
    pub radius: Option<f64>,
    /// The heightmap's picture: brightness 0 to 255, row by row, `width` wide.
    pub grey: Option<Buffer>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub intensity: Option<f64>,
    pub erase: Option<bool>,
    pub flatten: Option<bool>,
    pub centre: Option<Vec<i32>>,
    pub size: Option<u32>,
}

/// A region repeated `count` times next to itself in a direction.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct StackOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub count: u32,
    /// A unit step: one of x, y, z is 1 or -1.
    pub direction: Vec<i32>,
    pub include_air: bool,
    /// Whether the copy's biomes are set too; not when absent.
    pub biomes: Option<bool>,
}

/// The most blocks a magic wand selects.
const WAND_LIMIT: usize = 2_000_000;
/// The most segments a wand selection is outlined with; past them it is
/// outlined in coarser cells.
const OUTLINE_SEGMENTS: usize = 200_000;

/// The blocks the last magic wand selected.
type Wand = Arc<Mutex<Option<Arc<HashSet<[i32; 3]>>>>>;

/// Masks in WorldEdit's mask language, for a world at `version`; a list
/// matches where any of its masks does.
fn masks(texts: Option<&Vec<String>>, version: i32, named: &Named) -> Result<Option<Mask>> {
    match texts {
        Some(texts) => Ok(Some(Mask::any(
            texts
                .iter()
                .map(|t| Mask::parse_with(t, version, named).map_err(|e| error(e.to_string())))
                .collect::<Result<_>>()?,
        ))),
        None => Ok(None),
    }
}

/// What a formula's x, y and z are, by its name.
fn origin(name: Option<&str>) -> Result<Origin> {
    match name {
        Some("scaled") | None => Ok(Origin::Scaled),
        Some("center") => Ok(Origin::Centre),
        Some("world") => Ok(Origin::World),
        Some(other) => Err(error(format!("{other:?} is not scaled, center or world"))),
    }
}

fn expression(text: Option<&str>) -> Result<Expr> {
    Expr::parse(text.unwrap_or("")).map_err(|e| error(e.to_string()))
}

/// Whether a mask names the selection or the copy, which take work to find.
fn names_these(text: &str) -> bool {
    ["#region", "#sel", "#dregion", "#dsel", "#clipboard", "#copy"].iter().any(|w| text.contains(w))
}

/// Why a text is not a program of WorldEdit's expression language, or
/// nothing when it is. A `shape`'s knows `type` and `data`, the numbers of
/// the block it sets.
#[napi]
pub fn expression_problem(text: String, shape: Option<bool>) -> Option<String> {
    let read = if shape == Some(true) { Expr::parse_shape } else { Expr::parse };
    read(&text).err().map(|e| e.to_string())
}

/// The most regions selected at once.
const UNION_PARTS: usize = 64;

fn region(spec: &RegionSpec, wand: &Wand) -> Result<Region> {
    let points = || spec.points.clone().ok_or_else(|| error("this region needs points"));
    Ok(match spec.kind.as_str() {
        "box" => Region::Box(Selection::between(
            corner(spec.from.as_deref().unwrap_or(&[]), "from")?,
            corner(spec.to.as_deref().unwrap_or(&[]), "to")?,
        )),
        "prism" => {
            let p = points()?;
            if p.len() % 2 != 0 || p.len() > 2 * 4096 {
                return Err(error("a lasso needs up to 4096 x, z pairs"));
            }
            Region::Prism {
                points: p.as_chunks::<2>().0.to_vec(),
                min_y: spec.min_y.ok_or_else(|| error("a lasso needs its lowest height"))?,
                max_y: spec.max_y.ok_or_else(|| error("a lasso needs its highest height"))?,
            }
        }
        "brush" => {
            let p = points()?;
            if p.len() % 3 != 0 || p.is_empty() || p.len() > 3 * 65536 {
                return Err(error("a brush stroke needs up to 65536 x, y, z points"));
            }
            let radius = spec.radius.unwrap_or(0.5);
            if !(0.5..=64.0).contains(&radius) {
                return Err(error("a brush's radius is 0.5 to 64"));
            }
            let shape = match spec.shape.as_deref().unwrap_or("sphere") {
                "sphere" => BrushShape::Sphere,
                "cube" => BrushShape::Cube,
                "cylinder" => BrushShape::Cylinder { height: spec.height.unwrap_or(1).clamp(1, 384) },
                other => return Err(error(format!("{other:?} is not sphere, cylinder or cube"))),
            };
            Region::Brush { points: p.as_chunks::<3>().0.to_vec(), radius, shape }
        }
        "wand" => Region::Blocks(
            wand.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
                .ok_or_else(|| error("nothing is selected with the magic wand"))?,
        ),
        "shell" => Region::Shell(Shell {
            selection: Selection::between(
                corner(spec.from.as_deref().unwrap_or(&[]), "from")?,
                corner(spec.to.as_deref().unwrap_or(&[]), "to")?,
            ),
            faces: spec.faces.unwrap_or(false),
            thickness: spec.thickness.unwrap_or(1).clamp(1, 64),
        }),
        "shape" => Region::Shape(shape(spec)?),
        "line" => {
            let p = points()?;
            if p.len() % 3 != 0 || p.len() < 3 || p.len() > 3 * 4096 {
                return Err(error("a line needs up to 4096 x, y, z points"));
            }
            let radius = spec.radius.unwrap_or(0.0);
            if !(0.0..=16.0).contains(&radius) {
                return Err(error("a line's thickness is 0 to 16"));
            }
            let style =
                LineStyle { curved: spec.curved.unwrap_or(false), hollow: spec.hollow.unwrap_or(false) };
            let blocks = line(p.as_chunks::<3>().0, radius, style)
                .ok_or_else(|| error("the line would take more than 4 million blocks"))?;
            Region::Blocks(Arc::new(blocks))
        }
        "inscribed" => Region::Inscribed(
            Selection::between(
                corner(spec.from.as_deref().unwrap_or(&[]), "from")?,
                corner(spec.to.as_deref().unwrap_or(&[]), "to")?,
            ),
            match spec.shape.as_deref() {
                Some("ellipsoid") => Inscribed::Ellipsoid,
                Some("cylinder") => Inscribed::Cylinder,
                other => return Err(error(format!("{other:?} is not ellipsoid or cylinder"))),
            },
        ),
        "convex" => {
            let p = points()?;
            if p.len() % 3 != 0 {
                return Err(error("a convex selection needs x, y, z points"));
            }
            let hull = Hull::around(p.as_chunks::<3>().0).ok_or_else(|| {
                error(format!(
                    "a convex selection has 1 to {HULL_POINTS} corners, at most 4,096 blocks apart"
                ))
            })?;
            Region::Convex(Arc::new(hull))
        }
        "union" => {
            let parts = spec.parts.as_ref().filter(|p| !p.is_empty() && p.len() <= UNION_PARTS);
            let parts = parts.ok_or_else(|| error(format!("a union has 1 to {UNION_PARTS} regions")))?;
            if parts.iter().any(|p| p.kind == "union") {
                return Err(error("a union is made of regions, not of unions"));
            }
            Region::Union(parts.iter().map(|p| region(p, wand)).collect::<Result<_>>()?)
        }
        "formula" => {
            let Some([within]) = spec.parts.as_deref() else {
                return Err(error("a formula takes its blocks of one region"));
            };
            if within.kind == "formula" {
                return Err(error("a formula takes its blocks of a selection, not of a formula"));
            }
            let within = region(within, wand)?;
            let bounds = within.bounds().ok_or_else(|| error("the region holds no blocks"))?;
            let frame = Frame::over(&bounds, origin(spec.origin.as_deref())?);
            let expr = Expr::parse_shape(spec.expression.as_deref().unwrap_or(""))
                .map_err(|e| error(e.to_string()))?;
            let formula = Formula::new(expr, frame, spec.hollow.unwrap_or(false));
            Region::Formula(formula, Box::new(within))
        }
        other => {
            return Err(error(format!("{other:?} is not a kind of region")));
        }
    })
}

fn shape(spec: &RegionSpec) -> Result<Shape> {
    let at = corner(spec.from.as_deref().unwrap_or(&[]), "from")?;
    let radii = spec.radii.clone().unwrap_or_default();
    if radii.iter().any(|r| !(0.0..=f64::from(SHAPE_MAX)).contains(r)) {
        return Err(error(format!("a radius is 0 to {SHAPE_MAX}")));
    }
    let levels = || match spec.levels {
        Some(l) if l != 0 && l.abs() <= SHAPE_MAX => Ok(l),
        _ => Err(error(format!("a height or size is 1 to {SHAPE_MAX}, negative to go down"))),
    };
    let two = || {
        <[f64; 2]>::try_from(radii.as_slice()).map_err(|_| error("a cylinder or cone has two radii, x and z"))
    };
    let kind = match spec.shape.as_deref() {
        Some("ellipsoid") => ShapeKind::Ellipsoid {
            radius: <[f64; 3]>::try_from(radii.as_slice())
                .map_err(|_| error("an ellipsoid has three radii"))?,
        },
        Some("cylinder") => ShapeKind::Cylinder { radius: two()?, height: levels()? },
        Some("cone") => ShapeKind::Cone { radius: two()?, height: levels()? },
        Some("pyramid") => ShapeKind::Pyramid { size: levels()? },
        other => return Err(error(format!("{other:?} is not ellipsoid, cylinder, cone or pyramid"))),
    };
    Ok(Shape { kind, at, hollow: spec.hollow.unwrap_or(false) })
}

/// The most blocks a shape or line preview is outlined from.
const OUTLINE_BLOCKS: u64 = 8_000_000;
/// The most blocks a formula is computed for to outline it.
const FORMULA_OUTLINE_BLOCKS: u64 = 1_000_000;

/// The outline of a shape or a line, for a view to show where it goes
/// before it is applied, or of an inscribed or convex selection: as [`lasso_outline`], with the number of blocks.
/// Absent past 8 million blocks, and for a formula that looks at the world
/// or at the block it sets.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct RegionOutline {
    pub outline: Vec<i32>,
    pub step: u32,
    pub blocks: f64,
    pub from: Vec<i32>,
    pub to: Vec<i32>,
}

#[napi]
pub fn region_outline(spec: RegionSpec) -> Result<Option<RegionOutline>> {
    let set = match spec.kind.as_str() {
        "shape" | "inscribed" | "convex" | "formula" => {
            let shape = region(&spec, &Wand::default())?;
            let Some(b) = shape.bounds() else { return Ok(None) };
            // A formula is computed for each block, again as it is typed.
            let most = if spec.kind == "formula" { FORMULA_OUTLINE_BLOCKS } else { OUTLINE_BLOCKS };
            if shape.asks() || Selection::volume(&b) > most {
                return Ok(None);
            }
            let mut set = HashSet::new();
            for (cx, cz) in b.chunks() {
                let test = shape.chunk_test(cx, cz);
                for y in b.min[1]..=b.max[1] {
                    for z in b.min[2].max(cz * 16)..=b.max[2].min(cz * 16 + 15) {
                        for x in b.min[0].max(cx * 16)..=b.max[0].min(cx * 16 + 15) {
                            if test.contains([x, y, z]) {
                                set.insert([x, y, z]);
                            }
                        }
                    }
                }
            }
            set
        }
        "line" => match region(&spec, &Wand::default())? {
            Region::Blocks(set) => Arc::unwrap_or_clone(set),
            _ => return Ok(None),
        },
        other => {
            return Err(error(format!("{other:?} has no outline here; only shapes, lines and selections")));
        }
    };
    let Some(bounds) = Region::Blocks(Arc::new(set.clone())).bounds() else { return Ok(None) };
    Ok(fitted_outline(&set, OUTLINE_SEGMENTS).map(|(edges, step)| RegionOutline {
        outline: flat_edges(&edges),
        step: step.unsigned_abs(),
        blocks: to_f64(set.len() as u64),
        from: bounds.min.to_vec(),
        to: bounds.max.to_vec(),
    }))
}

/// Layers of a pattern on the surface of each column of a region.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct OverlayOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub pattern: Vec<PatternEntry>,
    pub layers: u32,
    /// The surface blocks to lay on, such as `grass_block`; every block but air without.
    pub mask: Option<Vec<String>>,
}

/// The biome of the cells a region reaches.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct BiomeOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    /// Such as `minecraft:desert`.
    pub biome: String,
    /// Change only cells of these biomes; every cell without.
    pub only: Option<Vec<String>>,
}

/// A region moved, its block data and entities with it.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct MoveOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    /// How far, x, y, z.
    pub by: Vec<i32>,
    /// Whether the moved air replaces what is at the new place.
    pub include_air: bool,
    /// Whether its biomes come along; not when absent.
    pub biomes: Option<bool>,
    /// What the region is left as where the moved blocks do not land; air when empty.
    pub leave: Vec<PatternEntry>,
}

/// A region put back as one of the world's backups holds it.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct RestoreOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    /// The backup's id, as the world's backups list it; empty with `generated`.
    pub backup: String,
    /// A world the game's server generated the region in ([`Editor::prepare_game_world`]):
    /// the region is put back as generated there, biomes too. The backup is then not read.
    pub generated: Option<String>,
}

/// Hollowing or naturalizing a region.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct TerrainOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    /// `hollow`, `naturalize`, `delete` (every chunk the region reaches),
    /// `prune` (every chunk of the dimension it does not reach), `drain`
    /// (fluids to air), `settle` (flowing fluids made sources), `deform`
    /// (blocks taken from where an expression says) or `revolve` (copies
    /// around an axis).
    pub kind: String,
    /// For hollowing: how thick a shell stays, 1 to 32.
    pub thickness: u32,
    /// For hollowing: what the inside becomes; air when empty.
    pub pattern: Vec<PatternEntry>,
    /// For pruning: chunks players spent at least this many minutes in are kept too.
    pub inhabited_minutes: Option<u32>,
    /// For draining and settling: which fluids, and whether a drain dries waterlogged blocks.
    pub fluids: Option<FluidChoice>,
    /// For deforming: the expression that moves x, y and z to the block to
    /// take, and what they are (`scaled`, `center` or `world`).
    pub expression: Option<String>,
    pub origin: Option<String>,
    /// For deforming: the blocks come from the clipboard, not from the world.
    pub from_clipboard: Option<bool>,
    /// For revolving: how many stand around the axis, the region the first,
    /// and the axis, x and z (a half is the border between two blocks).
    pub count: Option<u32>,
    pub axis: Option<Vec<f64>>,
}

/// The fluids a drain or a settle takes.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct FluidChoice {
    pub water: bool,
    pub lava: bool,
    /// Draining water: blocks that hold water no longer do.
    pub waterlogged: bool,
}

/// What an operation changed, or would change.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditSummary {
    pub name: String,
    pub blocks: f64,
    pub chunks: f64,
    /// Chunks of the box the game has not generated; left alone.
    pub ungenerated: f64,
    /// Chunks whose part below y 0 the game has still to make, where the box
    /// reaches there; nothing is set there.
    pub awaiting: f64,
    /// What a world of before 1.13 has not, by name with how many; left out.
    pub absent: Vec<RemovedData>,
    /// Entities added or removed.
    pub entities: f64,
    /// Block entities whose data it removes, such as chests with their
    /// contents, by type; data moved to another block is not counted.
    pub removed: Vec<RemovedData>,
    /// Biome cells whose biome it changes (columns before 1.15, and in the
    /// overworld of 1.15 to 1.17).
    pub biomes: f64,
    /// Chunks deleted, for the game to make anew.
    pub deleted: f64,
    /// Chunks a prune left because players spent long enough in them.
    pub kept: f64,
    pub millis: f64,
}

/// How many block entities of one type an operation removes.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct RemovedData {
    /// Such as `minecraft:chest`.
    pub id: String,
    pub count: f64,
}

/// A chunk an edit changed.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ChangedChunk {
    pub dimension: String,
    pub x: i32,
    pub z: i32,
}

/// The result of applying, undoing or redoing: what it did, and the chunks
/// that changed, which a view must draw again. `summary` is absent when
/// there was nothing to undo or redo, and when the step was cancelled.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditResult {
    pub summary: Option<EditSummary>,
    pub changed: Vec<ChangedChunk>,
    /// Stopped by [`Editor::cancel`] before it finished; it changed nothing.
    pub cancelled: bool,
    /// What the user should know about what was done, as sentences: for a
    /// restore, what the backup did not have or what changed form.
    pub notes: Vec<String>,
    /// Why a script did not run to its end, with the line; it changed nothing,
    /// and `notes` are what it printed until then.
    pub failed: Option<String>,
}

/// A script over a region ([`cubit_world::script`]).
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ScriptOperation {
    /// Its name in the history where the script gives itself none.
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub source: String,
    /// What its settings are, by key; the others are as the script has them.
    pub settings: Vec<ScriptValue>,
    /// Starts its random numbers.
    pub seed: u32,
}

/// What one setting of a script is, as text.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ScriptValue {
    pub key: String,
    pub value: String,
}

/// What a script says of itself ([`cubit_script::Head`]), and why it cannot run.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ScriptInfo {
    pub name: Option<String>,
    pub about: Option<String>,
    pub settings: Vec<ScriptSetting>,
    pub problem: Option<ScriptProblem>,
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct ScriptProblem {
    pub message: String,
    /// From 1; 0 where it stands nowhere in the script.
    pub line: u32,
}

/// One thing a script asks for.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ScriptSetting {
    pub key: String,
    pub label: String,
    /// `number`, `integer`, `text`, `yesno`, `choice`, `block`, `blocks` or `biome`.
    pub kind: String,
    /// What it is at first, as text: `yes` or `no` for a yes or no.
    pub first: String,
    pub least: Option<f64>,
    pub most: Option<f64>,
    /// What a choice offers.
    pub choices: Vec<String>,
}

/// Reads what a script says of itself, and whether it is one.
#[napi]
pub fn script_info(source: String) -> ScriptInfo {
    use cubit_script::{Head, Kind};
    let problem =
        cubit_world::script::problem(&source).map(|e| ScriptProblem { message: e.message, line: e.line });
    let head = Head::read(&source).unwrap_or_default();
    let settings = head.settings.iter().map(|s| {
        let (least, most) = match &s.kind {
            Kind::Number { least, most, .. } => (*least, *most),
            _ => (None, None),
        };
        let choices = if let Kind::Choice(all) = &s.kind { all.clone() } else { Vec::new() };
        let (kind, first) = (s.kind.name().to_owned(), s.kind.first());
        ScriptSetting { key: s.key.clone(), label: s.label.clone(), kind, first, least, most, choices }
    });
    ScriptInfo { settings: settings.collect(), name: head.name, about: head.about, problem }
}

/// How far the running step has come: chunks, or for a magic wand the
/// blocks found so far (with no total).
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditProgress {
    pub done: f64,
    /// 0 until the step knows how many chunks it has, and for a magic wand.
    pub total: f64,
    /// The part of a save that runs, counting files rather than chunks:
    /// "prepare" (region files), "backup" (the world's files), "write"
    /// (changed files) or "record" (files written, kept as a backup).
    /// Absent for an operation.
    pub step: Option<String>,
}

/// A save's parts, as [`Progress::phase`] numbers them.
const SAVE_STEPS: [&str; 4] = ["prepare", "backup", "write", "record"];

fn save_phase(step: CommitStep) -> u8 {
    match step {
        CommitStep::BackingUp => 2,
        CommitStep::Writing => 3,
        CommitStep::Recording => 4,
    }
}

fn wide(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// One operation of the history.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub name: String,
    pub blocks: f64,
    /// Biome cells (or columns) it changed.
    pub biomes: f64,
    pub chunks: f64,
    pub millis: f64,
    /// False for an operation undone and waiting to be redone.
    pub applied: bool,
}

/// What saving wrote.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct SaveResult {
    pub operations: u32,
    pub files: u32,
}

impl From<&Summary> for EditSummary {
    fn from(s: &Summary) -> Self {
        Self {
            name: s.name.clone(),
            blocks: to_f64(s.blocks),
            chunks: to_f64(s.chunks),
            ungenerated: to_f64(s.ungenerated),
            awaiting: to_f64(s.awaiting),
            absent: s
                .absent
                .iter()
                .map(|(id, &n)| RemovedData { id: id.clone(), count: to_f64(n) })
                .collect(),
            entities: to_f64(s.entities),
            removed: s
                .removed
                .iter()
                .map(|(id, &n)| RemovedData { id: id.clone(), count: to_f64(n) })
                .collect(),
            biomes: to_f64(s.biomes),
            deleted: to_f64(s.deleted),
            kept: to_f64(s.kept),
            millis: to_f64(s.millis),
        }
    }
}

fn dimension(name: &str) -> Result<Dimension> {
    Dimension::from_name(name).ok_or_else(|| error(format!("{name:?} is not overworld, nether or end")))
}

fn corner(v: &[i32], which: &str) -> Result<[i32; 3]> {
    <[i32; 3]>::try_from(v).map_err(|_| error(format!("{which} needs x, y and z")))
}

fn parse_state(text: &str) -> Result<BlockState> {
    text.trim().parse::<BlockState>().map_err(|e| error(format!("{text}: {e}")))
}

fn operation(op: &EditOperation, wand: &Wand, version: i32, named: &Named) -> Result<Operation> {
    let entries =
        op.pattern.iter().map(|e| Ok((parse_state(&e.block)?, e.weight))).collect::<Result<Vec<_>>>()?;
    let mask = masks(op.mask.as_ref(), version, named)?;
    if let Some(spec) = &op.region {
        let pattern = Pattern::weighted(entries).map_err(error)?;
        return Operation::fill_region(
            op.name.clone(),
            dimension(&op.dimension)?,
            region(spec, wand)?,
            pattern,
            mask,
        )
        .ok_or_else(|| error("the region holds no blocks"));
    }
    Ok(Operation::fill(
        op.name.clone(),
        dimension(&op.dimension)?,
        Selection::between(corner(&op.from, "from")?, corner(&op.to, "to")?),
        Pattern::weighted(entries).map_err(error)?,
        mask,
    ))
}

/// A paste of the clipboard: its lowest corner at `at`, turned clockwise by
/// `quarters` quarter turns after the mirror.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PasteOperation {
    pub name: String,
    pub dimension: String,
    pub at: Vec<i32>,
    /// 0 to 3 quarter turns clockwise, seen from above.
    pub quarters: i32,
    /// `none`, `north_south` or `east_west`.
    pub mirror: String,
    /// Whether the copy's air replaces what is there.
    pub include_air: bool,
    /// Whether the copy's biomes are set too; not when absent.
    pub biomes: Option<bool>,
}

/// What the clipboard holds.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ClipboardInfo {
    /// Along x, y and z, as copied.
    pub size: Vec<u32>,
    /// Blocks other than air.
    pub blocks: f64,
    /// Positions the world had a block for (the rest are left alone by a paste).
    pub positions: f64,
    pub block_entities: u32,
    /// Entities copied with the blocks: mobs, item frames, paintings, armor stands.
    pub entities: u32,
    pub data_version: i32,
    /// Whether it holds biomes, which a paste can set.
    pub biomes: bool,
    /// The structure file it was opened from; absent for a copy from a world.
    pub source: Option<String>,
}

/// A block a paste leaves out because the world's version lacks it.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct UnknownBlock {
    pub block: String,
    /// How many positions of the clipboard hold it.
    pub positions: f64,
}

/// Data a paste into another game version cannot carry over.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct LostData {
    /// Such as `the back of a sign`.
    pub what: String,
    pub count: f64,
}

/// How the clipboard fits a world of another game version: what pasting it
/// there translates, leaves out, and carries over as written.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ClipboardFit {
    pub from_version: i32,
    pub to_version: i32,
    /// The release of `from_version`, such as `1.16.5`, when Cubit knows it exactly.
    pub from_name: Option<String>,
    /// Made before 1.13 (an MCEdit schematic): `from_version` is the 1.13.2
    /// form it was brought into when read.
    pub legacy: bool,
    /// Kinds of block that change form (renamed, or properties fitted).
    pub changed: u32,
    /// Blocks the world's version lacks; the paste leaves those positions as they are.
    pub unknown: Vec<UnknownBlock>,
    /// Block entities and entities whose data was brought into this version's form.
    pub data_changed: u32,
    /// What this version cannot hold, with how often.
    pub data_lost: Vec<LostData>,
    /// Entities converted from the other edition.
    pub converted: u32,
    /// Of those, tamed animals, given to the player `setPetOwner` named.
    pub tamed: u32,
    /// Block entities converted from the other edition.
    pub converted_blocks: u32,
    /// `java` or `bedrock`: the edition the copy was made in, and this world's.
    pub from_edition: String,
    pub to_edition: String,
}

/// What a copy or cut did: the clipboard afterwards, and for a cut the edit.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct CopyResult {
    /// Absent when the copy was cancelled.
    pub clipboard: Option<ClipboardInfo>,
    pub edit: Option<EditResult>,
    pub cancelled: bool,
}

/// The copy, shared by every world open in this session.
static CLIPBOARD: Mutex<Option<Arc<Clipboard>>> = Mutex::new(None);
/// The file name the clipboard was opened from; none for a copy from a world.
static SOURCE: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn clipboard_now() -> Option<Arc<Clipboard>> {
    lock(&CLIPBOARD).clone()
}

fn set_clipboard(clip: Arc<Clipboard>, source: Option<String>) {
    *lock(&CLIPBOARD) = Some(clip);
    *lock(&SOURCE) = source;
}

/// The clipboard translated for a world of `version` and edition, kept for the clipboard it came from.
struct Fitted {
    owner: Option<Owner>,
    original: Arc<Clipboard>,
    version: i32,
    bedrock: bool,
    fitted: Arc<Clipboard>,
    translation: Translation,
}

static FITTED: Mutex<Option<Fitted>> = Mutex::new(None);

/// The clipboard in the form a world of `version` (a Bedrock world where
/// `bedrock` is true) has its blocks and entities, tamed animals given to
/// `owner`, and what translating it did; the clipboard itself when nothing
/// needs translating. A translation is worked out once per clipboard,
/// version, edition and owner.
pub(crate) fn clipboard_for(
    version: i32,
    bedrock: bool,
    owner: Option<Owner>,
) -> Option<(Arc<Clipboard>, Translation)> {
    let clip = clipboard_now()?;
    if clip.data_version() == version && !needs_converting(&clip, bedrock) {
        return Some((clip, Translation::default()));
    }
    let mut cache = lock(&FITTED);
    if let Some(f) = cache.as_ref().filter(|f| {
        Arc::ptr_eq(&f.original, &clip) && f.version == version && f.bedrock == bedrock && f.owner == owner
    }) {
        return Some((f.fitted.clone(), f.translation.clone()));
    }
    let (fitted, translation) = clip.for_world(version, bedrock, owner);
    let fitted = Arc::new(fitted);
    *cache = Some(Fitted {
        owner,
        original: clip,
        version,
        bedrock,
        fitted: fitted.clone(),
        translation: translation.clone(),
    });
    Some((fitted, translation))
}

/// Whether the clipboard holds entities or block entities of the other
/// edition than a world's.
pub(crate) fn needs_converting(clip: &Clipboard, bedrock: bool) -> bool {
    clip.entities().iter().any(|e| (e.get_str("id") == Some(cubit_bedrock::BEDROCK_ENTITY)) != bedrock)
        || clip
            .block_entity_list()
            .iter()
            .any(|(_, c)| (c.get_str("id") == Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY)) != bedrock)
}

fn info(c: &Clipboard) -> ClipboardInfo {
    let (blocks, positions) = c.counts();
    ClipboardInfo {
        size: c.size().to_vec(),
        blocks: to_f64(blocks),
        positions: to_f64(positions),
        block_entities: u32::try_from(c.block_entity_count()).unwrap_or(u32::MAX),
        entities: u32::try_from(c.entity_count()).unwrap_or(u32::MAX),
        data_version: c.data_version(),
        biomes: c.has_biomes(),
        source: lock(&SOURCE).clone(),
    }
}

/// Opens a structure file as the clipboard.
#[derive(Debug)]
pub struct ImportTask(PathBuf);

impl Task for ImportTask {
    type Output = ClipboardInfo;
    type JsValue = ClipboardInfo;

    fn compute(&mut self) -> Result<Self::Output> {
        let bytes =
            std::fs::read(&self.0).map_err(|e| error(format!("{} cannot be read: {e}", self.0.display())))?;
        let clip = Arc::new(structure::read(&bytes).map_err(error)?);
        let name = self.0.file_name().map(|n| n.to_string_lossy().into_owned());
        set_clipboard(clip.clone(), name);
        Ok(info(&clip))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Opens a structure file (`.schem`, `.nbt`, `.litematic`, `.mcstructure` or `.schematic`) as the
/// clipboard, for pasting into any open world.
#[napi]
pub fn import_structure(path: String) -> AsyncTask<ImportTask> {
    AsyncTask::new(ImportTask(PathBuf::from(path)))
}

/// Saves the clipboard as a structure file.
#[derive(Debug)]
pub struct ExportTask(PathBuf);

impl Task for ExportTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<Self::Output> {
        let clip = clipboard_now().ok_or_else(|| error("nothing has been copied yet"))?;
        let file_name = self.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let format = structure::Format::for_name(&file_name)
            .ok_or_else(|| error("the file name must end in .schem, .nbt, .litematic or .mcstructure"))?;
        let name =
            self.0.file_stem().map_or_else(|| "Cubit".to_owned(), |s| s.to_string_lossy().into_owned());
        let bytes = structure::write(&clip, format, &name).map_err(error)?;
        // Written beside the file, then moved over it: a failed write leaves an existing file whole.
        let partial = self.0.with_file_name(format!(".{file_name}.part"));
        std::fs::write(&partial, bytes)
            .map_err(|e| error(format!("{} cannot be written: {e}", self.0.display())))?;
        std::fs::rename(&partial, &self.0).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            error(format!("{} cannot be written: {e}", self.0.display()))
        })
    }

    fn resolve(&mut self, _env: Env, (): Self::Output) -> Result<Self::JsValue> {
        Ok(())
    }
}

/// Saves the clipboard as a structure file, in the format its extension
/// names and the clipboard's own game version.
#[napi]
pub fn export_structure(path: String) -> AsyncTask<ExportTask> {
    AsyncTask::new(ExportTask(PathBuf::from(path)))
}

/// What the clipboard holds now; absent before the first copy.
/// Edges as nine numbers each: from, to, outward.
fn flat_edges(edges: &[Edge]) -> Vec<i32> {
    edges
        .iter()
        .flat_map(|e| e.segment[0].into_iter().chain(e.segment[1]).chain(e.outward.map(i32::from)))
        .collect()
}

/// A lasso's outline: around exactly the columns it selects.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct LassoOutline {
    /// Nine numbers an edge, as [`WandSelection::outline`].
    pub outline: Vec<i32>,
    /// 1, or the side of the cells it is drawn in, as [`WandSelection::outline_step`].
    pub step: u32,
}

/// The outline of a lasso with these corners (x, z pairs) from `min_y` to
/// `max_y`; absent past 16 million columns, where a view draws its corners'
/// polygon instead.
#[napi]
pub fn lasso_outline(points: Vec<i32>, min_y: i32, max_y: i32) -> Result<Option<LassoOutline>> {
    if !points.len().is_multiple_of(2) || points.len() > 2 * 4096 {
        return Err(error("a lasso needs up to 4096 x, z pairs"));
    }
    Ok(prism_outline(points.as_chunks::<2>().0, min_y, max_y, OUTLINE_SEGMENTS)
        .map(|(edges, step)| LassoOutline { outline: flat_edges(&edges), step: step.unsigned_abs() }))
}

#[napi]
pub fn clipboard() -> Option<ClipboardInfo> {
    clipboard_now().as_deref().map(info)
}

/// The paste of the clipboard into a world of `version`, translated to it,
/// tamed animals given to `owner`.
fn paste_operation(
    op: &PasteOperation,
    version: i32,
    bedrock: bool,
    owner: Option<Owner>,
) -> Result<Operation> {
    let (clipboard, _) =
        clipboard_for(version, bedrock, owner).ok_or_else(|| error("nothing has been copied yet"))?;
    let mirror = match op.mirror.as_str() {
        "none" => Mirror::None,
        "north_south" => Mirror::NorthSouth,
        "east_west" => Mirror::EastWest,
        other => return Err(error(format!("{other:?} is not none, north_south or east_west"))),
    };
    let transform = Transform::new(Rotation::from_quarters(op.quarters), mirror);
    Ok(Operation::paste(
        op.name.clone(),
        dimension(&op.dimension)?,
        corner(&op.at, "at")?,
        clipboard,
        transform,
        op.include_air,
    )
    .with_biomes(op.biomes.unwrap_or(false)))
}

/// The block chunks among those an operation changed: what a view draws again.
fn changed(chunks: &[ChunkKey]) -> Vec<ChangedChunk> {
    chunks
        .iter()
        .filter(|(area, _, _)| area.part == cubit_world::chunk_data::Part::Blocks)
        .map(|&(area, x, z)| ChangedChunk { dimension: area.dimension.name().to_owned(), x, z })
        .collect()
}

/// The progress of the step running, if any.
type Running = Arc<Mutex<Option<Arc<Progress>>>>;

/// A world's stage, kept open while the world is edited.
#[napi]
#[derive(Debug)]
pub struct Editor {
    /// The world's data version, which pastes are translated to.
    version: i32,
    /// A Bedrock world: pastes bring Java entities into Bedrock's form.
    bedrock: bool,
    stage: Arc<Mutex<Stage>>,
    running: Running,
    wand: Wand,
    /// The player of this world whom tamed animals pasted from the other edition are given to.
    pet_owner: Mutex<Option<Owner>>,
    /// The last region copied from a backup, for its restore's Preview and Apply.
    restore_copy: Arc<Mutex<Option<RestoreCopy>>>,
    /// Where every edit may change blocks: WorldEdit's global mask, with its text.
    global_mask: Mutex<Option<HeldTo>>,
    /// What is selected, for masks that name it.
    selection: Mutex<Option<RegionSpec>>,
}

/// The global mask's text, with what it named when it was set.
#[derive(Clone, Debug)]
struct HeldTo {
    text: String,
    named: Named,
}

#[derive(Debug)]
pub struct OpenEditorTask(PathBuf);

impl Task for OpenEditorTask {
    type Output = Editor;
    type JsValue = Editor;

    fn compute(&mut self) -> Result<Self::Output> {
        let dir = Stage::location_for(&self.0).map_err(error)?;
        let stage = Stage::open(&dir, &self.0).map_err(error)?;
        Ok(Editor {
            version: stage.world_version(),
            bedrock: stage.is_bedrock(),
            stage: Arc::new(Mutex::new(stage)),
            running: Running::default(),
            wand: Wand::default(),
            pet_owner: Mutex::new(None),
            restore_copy: Arc::default(),
            global_mask: Mutex::new(None),
            selection: Mutex::new(None),
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Opens a world's stage for editing, with whatever an earlier session staged.
#[napi]
pub fn open_editor(world: String) -> AsyncTask<OpenEditorTask> {
    AsyncTask::new(OpenEditorTask(PathBuf::from(world)))
}

/// What an [`EditTask`] does.
#[derive(Debug)]
enum Step {
    Preview(Operation),
    Apply(Operation),
    /// A stack, built once its region is copied.
    Stack {
        spec: StackSpec,
        apply: bool,
    },
    /// A move, built once its region is copied.
    Move {
        spec: MoveSpec,
        apply: bool,
    },
    /// A restore, built once its region is copied from the backup.
    Restore {
        spec: RestoreSpec,
        apply: bool,
    },
    /// The blocks joined to one set to a pattern, built once they are found.
    Flood {
        spec: FloodSpec,
        apply: bool,
    },
    /// What a script makes, built by running it.
    Script {
        spec: ScriptSpec,
        apply: bool,
    },
    Undo,
    Redo,
}

#[derive(Debug)]
struct ScriptSpec {
    name: String,
    dimension: Dimension,
    region: Region,
    source: String,
    settings: Vec<(String, String)>,
    seed: u64,
}

#[derive(Debug)]
struct FloodSpec {
    name: String,
    dimension: Dimension,
    at: [i32; 3],
    radius: f64,
    pattern: Pattern,
}

#[derive(Debug)]
struct StackSpec {
    name: String,
    dimension: Dimension,
    region: Region,
    count: u32,
    direction: [i32; 3],
    include_air: bool,
    biomes: bool,
}

#[derive(Debug)]
pub struct EditorBackupsTask(PathBuf);

impl Task for EditorBackupsTask {
    type Output = Vec<crate::BackupInfo>;
    type JsValue = Vec<crate::BackupInfo>;

    fn compute(&mut self) -> Result<Self::Output> {
        let folders = crate::backup_folders(&self.0)?;
        let snapshots = crate::store().snapshots(&folders).map_err(error)?;
        Ok(snapshots.iter().rev().map(crate::BackupInfo::from).collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[derive(Debug)]
struct RestoreSpec {
    name: String,
    dimension: Dimension,
    region: Region,
    backup: String,
    generated: Option<std::path::PathBuf>,
}

/// The last region copied from a backup or a generated world: Preview and Apply read it once.
#[derive(Debug)]
struct RestoreCopy {
    backup: String,
    generated: Option<std::path::PathBuf>,
    dimension: Dimension,
    region: Region,
    copy: BackupCopy,
}

impl RestoreSpec {
    /// The restore as an operation, with what to tell about it: the region
    /// copied from the backup, or taken from `cache` when it was the last.
    fn operation(
        &self,
        stage: &Stage,
        cache: &Mutex<Option<RestoreCopy>>,
        progress: &Progress,
    ) -> cubit_world::Result<(Operation, Vec<String>)> {
        let mut cached = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let hit = cached.as_ref().is_some_and(|c| {
            c.backup == self.backup
                && c.generated == self.generated
                && c.dimension == self.dimension
                && c.region == self.region
        });
        if !hit && let Some(world) = &self.generated {
            let copy = stage.copy_from_world(world, self.dimension, &self.region, true, progress)?;
            *cached = Some(RestoreCopy {
                backup: self.backup.clone(),
                generated: self.generated.clone(),
                dimension: self.dimension,
                region: self.region.clone(),
                copy,
            });
        } else if !hit {
            let store = crate::store();
            let folders = crate::backup_folders(stage.world())
                .map_err(|e| cubit_world::Error::Edit { reason: e.to_string() })?;
            let snapshot = store
                .snapshots(&folders)
                .map_err(|e| cubit_world::Error::Edit { reason: e.to_string() })?
                .into_iter()
                .find(|s| s.id == self.backup)
                .ok_or_else(|| cubit_world::Error::Edit {
                    reason: "that backup is not one of this world's".into(),
                })?;
            let copy = stage.copy_from_backup(&store, &snapshot, self.dimension, &self.region, progress)?;
            *cached = Some(RestoreCopy {
                backup: self.backup.clone(),
                generated: None,
                dimension: self.dimension,
                region: self.region.clone(),
                copy,
            });
        }
        let copy = &cached.as_ref().expect("filled above").copy;
        let op = Operation::restore(self.name.clone(), self.dimension, self.region.clone(), copy)
            .ok_or_else(|| cubit_world::Error::Edit { reason: "the selection holds no blocks".into() })?;
        let notes = if self.generated.is_some() {
            match copy.absent.len() {
                0 => Vec::new(),
                n => vec![format!(
                    "The game's server did not generate {n} chunks of the selection; they stay as they are."
                )],
            }
        } else {
            restore_notes(copy, stage.world_version())
        };
        Ok((op, notes))
    }
}

/// What a restore should say: chunks the backup does not have, and what
/// bringing the backup into the world's version changed or could not keep.
fn restore_notes(copy: &BackupCopy, world_version: i32) -> Vec<String> {
    let mut notes = Vec::new();
    match copy.absent.len() {
        0 => {}
        1 => notes.push(
            "1 chunk of the selection was not generated when the backup was made; it stays as it is.".into(),
        ),
        n => notes.push(format!(
            "{n} chunks of the selection were not generated when the backup was made; they stay as they are."
        )),
    }
    let t = &copy.translation;
    if copy.data_version != world_version && (t.changed > 0 || t.data_changed > 0) {
        notes.push(format!(
            "The backup is from an older game version: {} kinds of block and {} block entities and entities were brought into the world's form.",
            t.changed, t.data_changed
        ));
    }
    if !t.unknown.is_empty() {
        let list: Vec<String> =
            t.unknown.iter().map(|(id, n)| format!("{n} {}", id.trim_start_matches("minecraft:"))).collect();
        notes.push(format!("Not in the world's version, left as the world has them: {}.", list.join(", ")));
    }
    if !t.data_lost.is_empty() {
        let list: Vec<String> = t.data_lost.iter().map(|(what, n)| format!("{n} x {what}")).collect();
        notes.push(format!("Not carried over: {}.", list.join(", ")));
    }
    notes
}

#[derive(Debug)]
struct MoveSpec {
    name: String,
    dimension: Dimension,
    region: Region,
    by: [i32; 3],
    include_air: bool,
    biomes: bool,
    leave: Pattern,
}

/// A region copied, its biomes too where they are to go along.
fn copied(
    stage: &Stage,
    dimension: Dimension,
    region: &Region,
    biomes: bool,
    progress: &Progress,
) -> cubit_world::Result<cubit_world::clipboard::Clipboard> {
    if biomes {
        stage.copy_with_biomes(dimension, region, progress)
    } else {
        stage.copy_region(dimension, region, progress)
    }
}

impl MoveSpec {
    /// The move as an operation: the region copied as the stage has it now.
    fn operation(&self, stage: &Stage, progress: &Progress) -> cubit_world::Result<Operation> {
        let clipboard = Arc::new(copied(stage, self.dimension, &self.region, self.biomes, progress)?);
        Operation::move_region(
            self.name.clone(),
            self.dimension,
            self.region.clone(),
            clipboard,
            self.by,
            self.include_air,
            self.leave.clone(),
        )
        .map(|op| op.with_biomes(self.biomes))
        .ok_or_else(|| cubit_world::Error::Edit { reason: "the region holds no blocks".into() })
    }
}

impl StackSpec {
    /// The stack as an operation: the region copied, then pasted after
    /// itself `count` times, each a whole copy's size along the direction.
    fn operation(&self, stage: &Stage, progress: &Progress) -> cubit_world::Result<Operation> {
        let bounds = self
            .region
            .bounds()
            .ok_or_else(|| cubit_world::Error::Edit { reason: "the region holds no blocks".into() })?;
        let clipboard = Arc::new(copied(stage, self.dimension, &self.region, self.biomes, progress)?);
        let size = [0, 1, 2].map(|i| bounds.max[i] - bounds.min[i] + 1);
        let step = [0, 1, 2].map(|i| self.direction[i] * size[i]);
        let first = [0, 1, 2].map(|i| bounds.min[i] + step[i]);
        Ok(Operation::stack(
            &self.name,
            self.dimension,
            first,
            step,
            self.count,
            clipboard,
            Transform::IDENTITY,
            self.include_air,
        )
        .with_biomes(self.biomes))
    }
}

#[derive(Debug)]
pub struct EditTask {
    stage: Arc<Mutex<Stage>>,
    step: Option<Step>,
    /// The global mask when the step was asked for, with its text.
    global_mask: Option<(Mask, String)>,
    running: Running,
    restore_copy: Arc<Mutex<Option<RestoreCopy>>>,
}

/// Marks a step as the one running while it lives.
struct RunningGuard(Running);

impl RunningGuard {
    fn start(running: &Running) -> (Self, Arc<Progress>) {
        let progress = Arc::new(Progress::new());
        *running.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&progress));
        (Self(Arc::clone(running)), progress)
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

impl Task for EditTask {
    type Output = EditResult;
    type JsValue = EditResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let step = self.step.take().ok_or_else(|| error("this edit ran already"))?;
        let (_guard, progress) = RunningGuard::start(&self.running);
        let none = || EditResult {
            summary: None,
            changed: Vec::new(),
            cancelled: false,
            notes: Vec::new(),
            failed: None,
        };
        let mut notes = Vec::new();
        // An edit held to the global mask says so in the history.
        let global = self.global_mask.clone();
        let held = |op: Operation| held(op, global.as_ref());
        let result = (|| -> cubit_world::Result<EditResult> {
            let step = match step {
                Step::Stack { spec, apply } => {
                    let op = spec.operation(&stage, &progress)?;
                    if apply { Step::Apply(op) } else { Step::Preview(op) }
                }
                Step::Move { spec, apply } => {
                    let op = spec.operation(&stage, &progress)?;
                    if apply { Step::Apply(op) } else { Step::Preview(op) }
                }
                Step::Restore { spec, apply } => {
                    let (op, n) = spec.operation(&stage, &self.restore_copy, &progress)?;
                    notes = n;
                    if apply { Step::Apply(op) } else { Step::Preview(op) }
                }
                Step::Flood { spec, apply } => {
                    let reach = Some(spec.radius);
                    let (blocks, whole) =
                        stage.flood_near(spec.dimension, spec.at, false, reach, WAND_LIMIT, &progress)?;
                    if !whole {
                        notes.push(format!("Stopped at {WAND_LIMIT} blocks."));
                    }
                    let region = Region::Blocks(Arc::new(blocks));
                    let op = Operation::fill_region(spec.name, spec.dimension, region, spec.pattern, None)
                        .ok_or_else(|| cubit_world::Error::Edit { reason: "no block there".to_owned() })?;
                    if apply { Step::Apply(op) } else { Step::Preview(op) }
                }
                Step::Script { spec, apply } => {
                    use cubit_world::script::{ScriptFailure, ScriptInput};
                    let input = ScriptInput {
                        source: &spec.source,
                        settings: &spec.settings,
                        seed: spec.seed,
                        name: &spec.name,
                    };
                    let run = match stage.run_script(&input, spec.dimension, &spec.region, &progress) {
                        Ok(run) => run,
                        Err(ScriptFailure::World(e)) => return Err(e),
                        Err(ScriptFailure::Script { error, lines }) => {
                            let failed = Some(error.to_string());
                            return Ok(EditResult { notes: lines, failed, ..none() });
                        }
                    };
                    notes = run.lines;
                    if run.more_lines > 0 {
                        notes.push(format!("... and {} more lines", run.more_lines));
                    }
                    let Some(op) = run.operation else {
                        let summary = Summary {
                            name: spec.name.clone(),
                            ungenerated: run.ungenerated,
                            ..Summary::default()
                        };
                        return Ok(EditResult { summary: Some((&summary).into()), notes, ..none() });
                    };
                    if apply { Step::Apply(op) } else { Step::Preview(op) }
                }
                other => other,
            };
            Ok(match step {
                Step::Stack { .. }
                | Step::Move { .. }
                | Step::Restore { .. }
                | Step::Flood { .. }
                | Step::Script { .. } => none(),
                Step::Preview(op) => EditResult {
                    summary: Some((&stage.preview_with(&held(op), &progress)?).into()),
                    changed: Vec::new(),
                    cancelled: false,
                    notes: std::mem::take(&mut notes),
                    failed: None,
                },
                Step::Apply(op) => {
                    let before = stage.applied();
                    let summary = stage.apply_with(&held(op), &progress)?;
                    // An operation that changed nothing is not recorded.
                    let chunks = if stage.applied() > before {
                        changed(&stage.history()[stage.applied() - 1].chunks)
                    } else {
                        Vec::new()
                    };
                    EditResult {
                        summary: Some((&summary).into()),
                        changed: chunks,
                        cancelled: false,
                        notes: std::mem::take(&mut notes),
                        failed: None,
                    }
                }
                Step::Undo => match stage.undo_with(&progress)? {
                    Some(s) => EditResult {
                        summary: Some((&s).into()),
                        changed: changed(&stage.history()[stage.applied()].chunks),
                        cancelled: false,
                        notes: Vec::new(),
                        failed: None,
                    },
                    None => none(),
                },
                Step::Redo => match stage.redo_with(&progress)? {
                    Some(s) => EditResult {
                        summary: Some((&s).into()),
                        changed: changed(&stage.history()[stage.applied() - 1].chunks),
                        cancelled: false,
                        notes: Vec::new(),
                        failed: None,
                    },
                    None => none(),
                },
            })
        })();
        match result {
            Ok(r) => Ok(r),
            Err(cubit_world::Error::Cancelled) => Ok(EditResult { cancelled: true, ..none() }),
            Err(e) => Err(error(e)),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[derive(Debug)]
pub struct CopyTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    region: Region,
    cut: bool,
    /// The global mask a cut clears within, with its text.
    global_mask: Option<(Mask, String)>,
}

/// The operation held to the global mask, its name in the history saying so.
fn held(op: Operation, global: Option<&(Mask, String)>) -> Operation {
    match global {
        Some((mask, text)) => {
            let name = format!("{}, within {text}", op.name);
            Operation { name, ..op.with_global_mask(Some(mask.clone())) }
        }
        None => op,
    }
}

impl Task for CopyTask {
    type Output = CopyResult;
    type JsValue = CopyResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        let cancelled = CopyResult { clipboard: None, edit: None, cancelled: true };
        let copy = match stage.copy_with_biomes(self.dimension, &self.region, &progress) {
            Ok(c) => Arc::new(c),
            Err(cubit_world::Error::Cancelled) => return Ok(cancelled),
            Err(e) => return Err(error(e)),
        };
        let mut edit = None;
        if self.cut {
            let air = Operation::cut_region("Cut", self.dimension, self.region.clone())
                .ok_or_else(|| error("the region holds no blocks"))?;
            let air = held(air, self.global_mask.as_ref());
            let before = stage.applied();
            match stage.apply_with(&air, &progress) {
                Ok(summary) => {
                    let chunks = if stage.applied() > before {
                        changed(&stage.history()[stage.applied() - 1].chunks)
                    } else {
                        Vec::new()
                    };
                    edit = Some(EditResult {
                        summary: Some((&summary).into()),
                        changed: chunks,
                        cancelled: false,
                        notes: Vec::new(),
                        failed: None,
                    });
                }
                // A cut stopped while clearing keeps nothing: neither the copy nor the change.
                Err(cubit_world::Error::Cancelled) => return Ok(cancelled),
                Err(e) => return Err(error(e)),
            }
        }
        set_clipboard(copy.clone(), None);
        let info = info(&copy);
        Ok(CopyResult { clipboard: Some(info), edit, cancelled: false })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[derive(Debug)]
pub struct WandTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    wand: Wand,
    dimension: Dimension,
    at: [i32; 3],
    exact: bool,
    /// The air of a hole rather than the blocks joined to one.
    hole: Option<Hole>,
}

impl Task for WandTask {
    type Output = WandSelection;
    type JsValue = WandSelection;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Its progress counts blocks found, with no total.
        let (_guard, progress) = RunningGuard::start(&self.running);
        let (blocks, complete) = match match self.hole {
            Some(hole) => stage.hole(self.dimension, self.at, hole, &progress),
            None => stage.flood_with(self.dimension, self.at, self.exact, WAND_LIMIT, &progress),
        } {
            Ok(found) => found,
            Err(cubit_world::Error::Cancelled) => {
                return Ok(WandSelection {
                    blocks: 0.0,
                    complete: false,
                    from: Vec::new(),
                    to: Vec::new(),
                    outline: None,
                    outline_step: 0,
                    cancelled: true,
                });
            }
            Err(e) => return Err(error(e)),
        };
        let set = Arc::new(blocks);
        let bounds =
            Region::Blocks(Arc::clone(&set)).bounds().ok_or_else(|| error("nothing was selected"))?;
        let count = to_f64(set.len() as u64);
        let lines = fitted_outline(&set, OUTLINE_SEGMENTS);
        *self.wand.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(set);
        Ok(WandSelection {
            blocks: count,
            complete,
            from: bounds.min.to_vec(),
            to: bounds.max.to_vec(),
            outline_step: lines.as_ref().map_or(0, |(_, step)| step.unsigned_abs()),
            outline: lines.map(|(l, _)| flat_edges(&l)),
            cancelled: false,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[derive(Debug)]
pub struct SaveTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    /// Save when true; discard when false.
    save: bool,
}

impl Task for SaveTask {
    type Output = SaveResult;
    type JsValue = SaveResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let operations = u32::try_from(stage.applied()).unwrap_or(u32::MAX);
        let mut files = 0;
        if self.save && stage.has_changes() && stage.is_bedrock() {
            let (_guard, progress) = RunningGuard::start(&self.running);
            let store = BackupStore::new(BackupStore::default_location());
            let written = stage
                .save_bedrock(&store, &mut |phase, done, total| {
                    progress.report(phase, wide(done), wide(total))
                })
                .map_err(error)?;
            files = u32::try_from(written).unwrap_or(u32::MAX);
        } else if self.save && stage.has_changes() {
            let (_guard, progress) = RunningGuard::start(&self.running);
            // A save stopped in the middle goes first: these may be its edits.
            cubit_world::stage::finish_interrupted_save(&stage.layout().main()).map_err(error)?;
            let prepared = stage.changes_with(&mut |done, total| progress.report(1, wide(done), wide(total)));
            let changes = match prepared {
                // Saved already, when what stopped Cubit came right after.
                Err(_) if stage.is_saved().unwrap_or(false) => Vec::new(),
                other => other.map_err(error)?,
            };
            // Refuses while the game has the world open, and backs it up first.
            if !changes.is_empty() {
                let store = BackupStore::new(BackupStore::default_location());
                let mut session = Session::edit_folders(stage.layout().folders(), store).map_err(error)?;
                let label = format!("Saved {operations} edit(s) from Cubit");
                session
                    .commit_with(&changes, &label, &mut |step, done, total| {
                        progress.report(save_phase(step), wide(done), wide(total));
                    })
                    .map_err(error)?;
            }
            files = u32::try_from(changes.len()).unwrap_or(u32::MAX);
        }
        stage.reset().map_err(error)?;
        Ok(SaveResult { operations: if self.save { operations } else { 0 }, files })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// A block a search found.
#[napi(object)]
#[derive(Debug)]
pub struct FoundBlock {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Its state, such as `minecraft:chest[facing=north,type=single,waterlogged=false]`.
    pub block: String,
}

/// What a search for blocks found: the nearest (up to 10,000), nearest
/// first, how many in all, and the chunks looked through.
#[napi(object)]
#[derive(Debug)]
pub struct FindResult {
    pub found: Vec<FoundBlock>,
    pub total: f64,
    pub chunks: f64,
    pub cancelled: bool,
}

/// One block of a count: its whole state and how many.
#[napi(object)]
#[derive(Debug)]
pub struct BlockCount {
    /// Such as `minecraft:oak_log[axis=y]`.
    pub block: String,
    pub count: f64,
}

/// How many of each block a region or the copy holds, the most first, and
/// the positions without a block (outside the world's heights, in chunks
/// not generated, left out of a copy).
#[napi(object)]
#[derive(Debug)]
pub struct CountResult {
    pub counts: Vec<BlockCount>,
    pub empty: f64,
    pub total: f64,
    pub cancelled: bool,
}

fn count_result(d: &cubit_world::distribution::Distribution) -> CountResult {
    CountResult {
        counts: d
            .counts
            .iter()
            .map(|(s, n)| BlockCount { block: s.to_string(), count: to_f64(*n) })
            .collect(),
        empty: to_f64(d.empty),
        total: to_f64(d.total),
        cancelled: false,
    }
}

#[derive(Debug)]
pub struct CountTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    region: Region,
}

impl Task for CountTask {
    type Output = CountResult;
    type JsValue = CountResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        match stage.distribution(self.dimension, &self.region, &progress) {
            Ok(d) => Ok(count_result(&d)),
            Err(cubit_world::Error::Cancelled) => {
                Ok(CountResult { counts: Vec::new(), empty: 0.0, total: 0.0, cancelled: true })
            }
            Err(e) => Err(error(e)),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// What trimming the selection found: the smallest box holding the blocks
/// kept, none when no block is.
#[napi(object)]
#[derive(Debug)]
pub struct TrimResult {
    pub from: Option<Vec<i32>>,
    pub to: Option<Vec<i32>>,
    pub cancelled: bool,
}

#[derive(Debug)]
pub struct TrimTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    region: Region,
    mask: Option<Mask>,
}

impl Task for TrimTask {
    type Output = TrimResult;
    type JsValue = TrimResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        match stage.trimmed(self.dimension, &self.region, self.mask.as_ref(), &progress) {
            Ok(b) => Ok(TrimResult {
                from: b.map(|b| b.min.to_vec()),
                to: b.map(|b| b.max.to_vec()),
                cancelled: false,
            }),
            Err(cubit_world::Error::Cancelled) => Ok(TrimResult { from: None, to: None, cancelled: true }),
            Err(e) => Err(error(e)),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// How many of each block the copy holds; `None` without one.
#[napi]
pub fn clipboard_count() -> Option<CountResult> {
    clipboard_now().map(|c| count_result(&c.distribution()))
}

#[derive(Debug)]
pub struct FindTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    mask: Mask,
    within: Option<Region>,
    near: [i32; 3],
}

impl Task for FindTask {
    type Output = FindResult;
    type JsValue = FindResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        match stage.find(self.dimension, &self.mask, self.within.as_ref(), self.near, &progress) {
            Ok(f) => Ok(FindResult {
                found: f
                    .positions
                    .into_iter()
                    .map(|([x, y, z], s)| FoundBlock { x, y, z, block: s.to_string() })
                    .collect(),
                total: to_f64(f.total),
                chunks: to_f64(f.chunks),
                cancelled: false,
            }),
            Err(cubit_world::Error::Cancelled) => {
                Ok(FindResult { found: Vec::new(), total: 0.0, chunks: 0.0, cancelled: true })
            }
            Err(e) => Err(error(e)),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

impl Editor {
    /// The global mask as it is now, with its text.
    /// The global mask as it is now: `#dregion` is what is selected now, all
    /// else it names what was there when it was set.
    fn held_to(&self) -> Result<Option<(Mask, String)>> {
        let Some(held) = lock(&self.global_mask).clone() else { return Ok(None) };
        let mut named = held.named;
        if held.text.contains("#d") {
            // With nothing selected it matches nothing, as in WorldEdit.
            named.region_now = Some(self.selected()?.unwrap_or_else(|| Region::Union(Vec::new())));
        }
        let mask = Mask::parse_with(&held.text, self.version, &named).map_err(|e| error(e.to_string()))?;
        Ok(Some((mask, held.text)))
    }

    fn selected(&self) -> Result<Option<Region>> {
        lock(&self.selection).as_ref().map(|spec| region(spec, &self.wand)).transpose()
    }

    /// What the masks may name: the selection and the copy, found only where one of them does.
    fn named(&self, texts: Option<&[String]>) -> Result<Named> {
        if !texts.unwrap_or(&[]).iter().any(|t| names_these(t)) {
            return Ok(Named::default());
        }
        let region = self.selected()?;
        let clipboard = clipboard_for(self.version, self.bedrock, *lock(&self.pet_owner)).map(|(c, _)| c);
        Ok(Named { region_now: region.clone(), region, clipboard })
    }

    fn copy_task(&self, dimension_name: String, spec: &RegionSpec, cut: bool) -> Result<AsyncTask<CopyTask>> {
        Ok(AsyncTask::new(CopyTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&dimension_name)?,
            region: region(spec, &self.wand)?,
            cut,
            global_mask: self.held_to()?,
        }))
    }

    fn smooth_operation(&self, op: &SmoothOperation) -> Result<Operation> {
        let iterations = op.iterations.clamp(1, 20);
        Operation::smooth(
            op.name.clone(),
            dimension(&op.dimension)?,
            region(&op.region, &self.wand)?,
            iterations,
            masks(op.mask.as_ref(), self.version, &self.named(op.mask.as_deref())?)?,
        )
        .ok_or_else(|| error("the region holds no blocks"))
    }

    /// A brush stroke's step: a flood is worked out as it runs, the rest at once.
    fn brush_step(&self, op: &BrushOperation, apply: bool) -> Result<Step> {
        if op.kind != "flood" {
            let op = self.brush_operation(op)?;
            return Ok(if apply { Step::Apply(op) } else { Step::Preview(op) });
        }
        let entries = op
            .pattern
            .iter()
            .flatten()
            .map(|e| Ok((parse_state(&e.block)?, e.weight)))
            .collect::<Result<Vec<_>>>()?;
        let at =
            region(&op.region, &self.wand)?.bounds().ok_or_else(|| error("the region holds no blocks"))?.min;
        let spec = FloodSpec {
            name: op.name.clone(),
            dimension: dimension(&op.dimension)?,
            at,
            radius: op.radius.unwrap_or(16.0).clamp(0.5, 64.0),
            pattern: Pattern::weighted(entries).map_err(error)?,
        };
        Ok(Step::Flood { spec, apply })
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // The seed is a whole number below 2^53.
    fn brush_operation(&self, op: &BrushOperation) -> Result<Operation> {
        use cubit_world::terrain::{Heightmap, Terrain};
        let small = |v: Option<u32>, default: u8, max: u8| {
            u8::try_from(v.unwrap_or(u32::from(default)).min(u32::from(max))).unwrap_or(default)
        };
        if matches!(op.kind.as_str(), "forest" | "tree") {
            let kinds = op
                .trees
                .iter()
                .flatten()
                .map(|id| {
                    cubit_world::tree::Kind::parse(id)
                        .ok_or_else(|| error(format!("{id} is no kind of tree")))
                })
                .collect::<Result<Vec<_>>>()?;
            if kinds.is_empty() {
                return Err(error("a forest names its trees"));
            }
            return Operation::forest(
                op.name.clone(),
                dimension(&op.dimension)?,
                region(&op.region, &self.wand)?,
                kinds,
                f64::from(op.density.unwrap_or(5).min(100)) / 100.0,
                op.seed.unwrap_or(0.0).abs() as u64,
                op.kind == "tree",
            )
            .ok_or_else(|| error("the region holds no blocks"));
        }
        if matches!(op.kind.as_str(), "features" | "feature") {
            let kinds = op
                .features
                .iter()
                .flatten()
                .map(|id| {
                    cubit_world::feature::KindInfo::parse(id)
                        .ok_or_else(|| error(format!("{id} is no kind of feature")))
                })
                .collect::<Result<Vec<_>>>()?;
            if kinds.is_empty() {
                return Err(error("name the features to place"));
            }
            return Operation::features(
                op.name.clone(),
                dimension(&op.dimension)?,
                region(&op.region, &self.wand)?,
                kinds,
                f64::from(op.density.unwrap_or(1).min(100)) / 100.0,
                op.seed.unwrap_or(0.0).abs() as u64,
                op.kind == "feature",
            )
            .ok_or_else(|| error("the region holds no blocks"));
        }
        let terrain = match op.kind.as_str() {
            "morph" => Terrain::Morph {
                erode_faces: small(op.erode_faces, 3, 6),
                erode_passes: small(op.erode_passes, 1, 20),
                dilate_faces: small(op.dilate_faces, 3, 6),
                dilate_passes: small(op.dilate_passes, 1, 20),
            },
            "raise" => Terrain::Raise,
            "lower" => Terrain::Lower,
            "gravity" => Terrain::Gravity,
            "snow" => Terrain::Snow { stack: op.stack.unwrap_or(false) },
            "thaw" => Terrain::Thaw,
            "green" => Terrain::Green { coarse: op.coarse.unwrap_or(false) },
            "flora" => Terrain::Flora { density: f64::from(op.density.unwrap_or(5).min(100)) / 100.0 },
            "splatter" => {
                let entries = op
                    .pattern
                    .as_ref()
                    .ok_or_else(|| error("a splatter names its blocks"))?
                    .iter()
                    .map(|e| Ok((parse_state(&e.block)?, e.weight)))
                    .collect::<Result<Vec<_>>>()?;
                let points = op.points.as_deref().unwrap_or(&[]);
                if points.is_empty() || !points.len().is_multiple_of(3) {
                    return Err(error("a splatter gives its stroke as x, y, z points"));
                }
                Terrain::Splatter {
                    pattern: Pattern::weighted(entries).map_err(error)?,
                    decay: small(op.decay, 1, 10),
                    seed: op.seed.unwrap_or(0.0).abs() as u64,
                    points: points.as_chunks::<3>().0.to_vec(),
                    radius: op.radius.unwrap_or(2.0).clamp(0.5, 64.0),
                }
            }
            "heightmap" => {
                let (width, height) = (op.width.unwrap_or(0), op.height.unwrap_or(0));
                let grey = op.grey.as_ref().map(|b| b.to_vec()).unwrap_or_default();
                if width == 0 || height == 0 || grey.len() != (width as usize) * (height as usize) {
                    return Err(error("a heightmap needs its picture, width times height bytes"));
                }
                Terrain::Heightmap(Heightmap {
                    grey: std::sync::Arc::new(grey),
                    width,
                    height,
                    intensity: op.intensity.unwrap_or(5.0).clamp(0.0, 256.0),
                    erase: op.erase.unwrap_or(false),
                    flatten: op.flatten.unwrap_or(false),
                    centre: corner(op.centre.as_deref().unwrap_or(&[]), "centre")?,
                    size: i32::try_from(op.size.unwrap_or(5).clamp(1, 64)).unwrap_or(5),
                })
            }
            other => return Err(error(format!("{other} is not a terrain brush"))),
        };
        Operation::terrain(
            op.name.clone(),
            dimension(&op.dimension)?,
            region(&op.region, &self.wand)?,
            terrain,
        )
        .ok_or_else(|| error("the region holds no blocks"))
    }

    fn stack_spec(&self, op: &StackOperation) -> Result<StackSpec> {
        let direction = corner(&op.direction, "direction")?;
        if direction.iter().map(|v| v.abs()).sum::<i32>() != 1 {
            return Err(error("a stack goes one step along x, y or z"));
        }
        Ok(StackSpec {
            name: op.name.clone(),
            dimension: dimension(&op.dimension)?,
            region: region(&op.region, &self.wand)?,
            count: op.count.clamp(1, 256),
            direction,
            include_air: op.include_air,
            biomes: op.biomes.unwrap_or(false),
        })
    }

    fn biome_operation(&self, op: &BiomeOperation) -> Result<Operation> {
        let biome = op.biome.trim();
        if biome.is_empty() || biome.len() > 200 {
            return Err(error("name a biome, such as desert"));
        }
        Operation::set_biome(
            op.name.clone(),
            dimension(&op.dimension)?,
            region(&op.region, &self.wand)?,
            biome,
            op.only.clone(),
        )
        .ok_or_else(|| error("the region holds no blocks"))
    }

    fn terrain_operation(&self, op: &TerrainOperation) -> Result<Operation> {
        let (dimension, region) = (dimension(&op.dimension)?, region(&op.region, &self.wand)?);
        let made = match op.kind.as_str() {
            "hollow" => {
                let entries = op
                    .pattern
                    .iter()
                    .map(|e| Ok((parse_state(&e.block)?, e.weight)))
                    .collect::<Result<Vec<_>>>()?;
                let pattern = if entries.is_empty() {
                    Pattern::single(BlockState::new("minecraft:air"))
                } else {
                    Pattern::weighted(entries).map_err(error)?
                };
                let thickness = op.thickness.clamp(1, cubit_world::hollow::THICKNESS_MAX);
                Operation::hollow(op.name.clone(), dimension, region, thickness, pattern)
            }
            "naturalize" => Operation::naturalize(op.name.clone(), dimension, region),
            "delete" => Operation::delete_chunks(op.name.clone(), dimension, region),
            // The game counts 20 ticks a second.
            "prune" => Operation::prune(
                op.name.clone(),
                dimension,
                region,
                op.inhabited_minutes.map(|m| i64::from(m) * 1200),
            ),
            "deform" => {
                let origin = origin(op.origin.as_deref())?;
                let expr = expression(op.expression.as_deref())?;
                let made = Operation::deform(op.name.clone(), dimension, region, expr, origin);
                if op.from_clipboard == Some(true) {
                    let (copy, _) = clipboard_for(self.version, self.bedrock, *lock(&self.pet_owner))
                        .ok_or_else(|| error("nothing has been copied yet"))?;
                    made.map(|m| m.taking_from(copy, origin))
                } else {
                    made
                }
            }
            "revolve" => {
                let count = op.count.unwrap_or(0);
                if !(2..=REVOLVE_MAX).contains(&count) {
                    return Err(error(format!("revolving makes 2 to {REVOLVE_MAX}")));
                }
                let axis = match op.axis.as_deref() {
                    Some(&[x, z]) if [x, z].iter().all(|v| v.abs() <= 3e7 && (v * 2.0).fract() == 0.0) => {
                        [x, z]
                    }
                    _ => return Err(error("the axis is at whole or half blocks, x and z")),
                };
                Operation::revolve(op.name.clone(), dimension, region, Revolution { count, axis })
            }
            "drain" | "settle" => {
                let choice = op.fluids.as_ref().ok_or_else(|| error("name the fluids to drain or settle"))?;
                if !choice.water && !choice.lava {
                    return Err(error("choose water, lava or both"));
                }
                let action = if op.kind == "drain" {
                    FluidAction::Drain { waterlogged: choice.waterlogged }
                } else {
                    FluidAction::Settle
                };
                Operation::fluids(
                    op.name.clone(),
                    dimension,
                    region,
                    Fluids { action, water: choice.water, lava: choice.lava },
                )
            }
            other => {
                return Err(error(format!(
                    "{other:?} is not hollow, naturalize, delete, prune, drain or settle"
                )));
            }
        };
        made.ok_or_else(|| error("the region holds no blocks"))
    }

    fn overlay_operation(&self, op: &OverlayOperation) -> Result<Operation> {
        let entries =
            op.pattern.iter().map(|e| Ok((parse_state(&e.block)?, e.weight))).collect::<Result<Vec<_>>>()?;
        Operation::overlay(
            op.name.clone(),
            dimension(&op.dimension)?,
            region(&op.region, &self.wand)?,
            Pattern::weighted(entries).map_err(error)?,
            op.layers.clamp(1, OVERLAY_MAX),
            masks(op.mask.as_ref(), self.version, &self.named(op.mask.as_deref())?)?,
        )
        .ok_or_else(|| error("the region holds no blocks"))
    }

    fn restore_spec(&self, op: &RestoreOperation) -> Result<RestoreSpec> {
        Ok(RestoreSpec {
            name: op.name.clone(),
            dimension: dimension(&op.dimension)?,
            region: region(&op.region, &self.wand)?,
            backup: op.backup.clone(),
            generated: op.generated.as_ref().map(std::path::PathBuf::from),
        })
    }

    fn move_spec(&self, op: &MoveOperation) -> Result<MoveSpec> {
        let leave = if op.leave.is_empty() {
            Pattern::single(BlockState::new("minecraft:air"))
        } else {
            let entries = op
                .leave
                .iter()
                .map(|e| Ok((parse_state(&e.block)?, e.weight)))
                .collect::<Result<Vec<_>>>()?;
            Pattern::weighted(entries).map_err(error)?
        };
        Ok(MoveSpec {
            name: op.name.clone(),
            dimension: dimension(&op.dimension)?,
            region: region(&op.region, &self.wand)?,
            by: corner(&op.by, "by")?,
            include_air: op.include_air,
            biomes: op.biomes.unwrap_or(false),
            leave,
        })
    }

    fn script_spec(&self, op: ScriptOperation) -> Result<ScriptSpec> {
        Ok(ScriptSpec {
            dimension: dimension(&op.dimension)?,
            region: region(&op.region, &self.wand)?,
            name: op.name,
            source: op.source,
            settings: op.settings.into_iter().map(|s| (s.key, s.value)).collect(),
            seed: u64::from(op.seed),
        })
    }

    fn task(&self, step: Step) -> Result<AsyncTask<EditTask>> {
        Ok(AsyncTask::new(EditTask {
            stage: self.stage.clone(),
            step: Some(step),
            global_mask: self.held_to()?,
            running: self.running.clone(),
            restore_copy: self.restore_copy.clone(),
        }))
    }
}

#[napi]
impl Editor {
    /// Why a mask's text is not a mask of this world, or nothing when it is.
    #[napi]
    pub fn mask_problem(&self, text: String) -> Option<String> {
        let named = match self.named(Some(std::slice::from_ref(&text))) {
            Ok(named) => named,
            Err(e) => return Some(e.reason.to_string()),
        };
        Mask::parse_with(&text, self.version, &named).err().map(|e| e.to_string())
    }

    /// Says what is selected, for the masks `#region` and `#dregion`.
    #[napi]
    pub fn set_selection(&self, region: Option<RegionSpec>) {
        *lock(&self.selection) = region;
    }

    /// Holds every edit from now on to a mask, or with none frees them:
    /// WorldEdit's `//gmask`. Biomes, entities and whole chunks are not held to it.
    #[napi]
    pub fn set_global_mask(&self, text: Option<String>) -> Result<()> {
        let held = match text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => {
                let text = t.to_owned();
                let mut named = self.named(Some(std::slice::from_ref(&text)))?;
                // `#dregion` may name what is selected later on.
                named.region_now.get_or_insert_with(|| Region::Union(Vec::new()));
                Mask::parse_with(&text, self.version, &named).map_err(|e| error(e.to_string()))?;
                Some(HeldTo { text, named })
            }
            None => None,
        };
        *lock(&self.global_mask) = held;
        Ok(())
    }

    /// How far the step running has come; absent when none runs.
    #[napi]
    pub fn progress(&self) -> Option<EditProgress> {
        let running = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        running.as_ref().map(|p| EditProgress {
            done: to_f64(p.done()),
            total: to_f64(p.total()),
            step: usize::from(p.phase())
                .checked_sub(1)
                .and_then(|i| SAVE_STEPS.get(i))
                .map(|s| (*s).to_owned()),
        })
    }

    /// Asks the operation or preview running to stop before its next chunk;
    /// it then resolves as cancelled, having changed nothing. Undo and redo
    /// always finish.
    #[napi]
    pub fn cancel(&self) {
        if let Some(p) = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            p.cancel();
        }
    }

    /// Counts what an operation would change, staging nothing.
    #[napi]
    pub fn preview(&self, op: EditOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(operation(&op, &self.wand, self.version, &self.named(op.mask.as_deref())?)?))
    }

    /// Stages an operation and records it in the history.
    #[napi]
    pub fn apply(&self, op: EditOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(operation(&op, &self.wand, self.version, &self.named(op.mask.as_deref())?)?))
    }

    /// Counts what a terrain brush stroke would change.
    #[napi]
    pub fn preview_brush(&self, op: BrushOperation) -> Result<AsyncTask<EditTask>> {
        self.task(self.brush_step(&op, false)?)
    }

    /// Stages a terrain brush stroke: morph, raise, lower, gravity, snow, splatter or a heightmap.
    #[napi]
    pub fn brush(&self, op: BrushOperation) -> Result<AsyncTask<EditTask>> {
        self.task(self.brush_step(&op, true)?)
    }

    /// Counts what smoothing would change.
    #[napi]
    pub fn preview_smooth(&self, op: SmoothOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.smooth_operation(&op)?))
    }

    /// Stages ground smoothing over a region.
    #[napi]
    pub fn smooth(&self, op: SmoothOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.smooth_operation(&op)?))
    }

    /// Counts what stacking would change.
    #[napi]
    pub fn preview_stack(&self, op: StackOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Stack { spec: self.stack_spec(&op)?, apply: false })
    }

    /// Stages a stack: the region repeated next to itself.
    #[napi]
    pub fn stack(&self, op: StackOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Stack { spec: self.stack_spec(&op)?, apply: true })
    }

    /// The kinds of natural feature whose blocks the world's version has, in the order to list them.
    #[napi]
    pub fn feature_kinds(&self) -> Vec<FeatureKind> {
        cubit_world::feature::KINDS
            .iter()
            .filter(|k| k.in_version(self.version))
            .map(|k| FeatureKind {
                id: k.id.to_owned(),
                name: k.name.to_owned(),
                group: k.group.to_owned(),
                block: format!("minecraft:{}", k.block),
            })
            .collect()
    }

    /// The kinds of tree whose blocks the world's version has, in the order to list them.
    #[napi]
    pub fn tree_kinds(&self) -> Vec<TreeKind> {
        cubit_world::tree::KINDS
            .iter()
            .filter(|k| k.kind.in_version(self.version))
            .map(|k| TreeKind {
                id: k.id.to_owned(),
                name: k.name.to_owned(),
                crown: format!("minecraft:{}", k.crown),
            })
            .collect()
    }

    /// The lowest and highest heights blocks can be at in the chunk that
    /// holds x, z; absent where the game has not generated it. Refused while
    /// an operation runs.
    #[napi]
    pub fn height_range(&self, dimension_name: String, x: i32, z: i32) -> Result<Option<Vec<i32>>> {
        // Called on the app's main thread: refused, not waited for, while an operation holds the stage.
        let stage = match self.stage.try_lock() {
            Ok(stage) => stage,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(error("an operation is running")),
        };
        Ok(stage.height_range(dimension(&dimension_name)?, x, z).map_err(error)?.map(|(lo, hi)| vec![lo, hi]))
    }

    /// Counts what setting a biome would change.
    #[napi]
    pub fn preview_biome(&self, op: BiomeOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.biome_operation(&op)?))
    }

    /// Stages a biome for the cells a region reaches.
    #[napi]
    pub fn set_biome(&self, op: BiomeOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.biome_operation(&op)?))
    }

    /// Counts what an overlay would change.
    #[napi]
    pub fn preview_overlay(&self, op: OverlayOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.overlay_operation(&op)?))
    }

    /// Stages an overlay: layers of the pattern on the surface.
    #[napi]
    pub fn overlay(&self, op: OverlayOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.overlay_operation(&op)?))
    }

    /// Counts what hollowing or naturalizing would change.
    #[napi]
    pub fn preview_terrain(&self, op: TerrainOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.terrain_operation(&op)?))
    }

    /// Stages hollowing or naturalizing a region.
    #[napi]
    pub fn terrain(&self, op: TerrainOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.terrain_operation(&op)?))
    }

    /// The world's backups, newest first: what a region can be restored from.
    #[napi]
    pub fn backups(&self) -> AsyncTask<EditorBackupsTask> {
        let world = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world().to_owned();
        AsyncTask::new(EditorBackupsTask(world))
    }

    /// Counts what restoring a region from a backup would change.
    #[napi]
    pub fn preview_restore(&self, op: RestoreOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Restore { spec: self.restore_spec(&op)?, apply: false })
    }

    /// Stages restoring a region from one of the world's backups.
    #[napi]
    pub fn restore(&self, op: RestoreOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Restore { spec: self.restore_spec(&op)?, apply: true })
    }

    /// Runs a script over a region and counts what it would change.
    #[napi]
    pub fn preview_script(&self, op: ScriptOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Script { spec: self.script_spec(op)?, apply: false })
    }

    /// Runs a script over a region and stages what it makes as one operation.
    #[napi]
    pub fn script(&self, op: ScriptOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Script { spec: self.script_spec(op)?, apply: true })
    }

    /// Counts what a move would change.
    #[napi]
    pub fn preview_move(&self, op: MoveOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Move { spec: self.move_spec(&op)?, apply: false })
    }

    /// Stages a move of the region.
    #[napi(js_name = "moveRegion")]
    pub fn move_region(&self, op: MoveOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Move { spec: self.move_spec(&op)?, apply: true })
    }

    /// Selects with the magic wand: the blocks joined to `at` that are the
    /// same block, or with `exact` the same state, kept for operations on
    /// the `wand` region.
    #[napi]
    pub fn select_wand(
        &self,
        dimension_name: String,
        at: Vec<i32>,
        exact: bool,
        hole: Option<HoleSpec>,
    ) -> Result<AsyncTask<WandTask>> {
        Ok(AsyncTask::new(WandTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            wand: self.wand.clone(),
            dimension: dimension(&dimension_name)?,
            at: corner(&at, "at")?,
            exact,
            hole: hole.map(|h| Hole { radius: h.radius, depth: h.depth, around: h.around }),
        }))
    }

    /// How the clipboard fits this world when it comes from another game
    /// version or edition; absent without a clipboard or when it needs no
    /// translating.
    #[napi]
    pub fn clipboard_fit(&self) -> Option<ClipboardFit> {
        let clip = clipboard_now()?;
        let from = clip.data_version();
        let other_edition = needs_converting(&clip, self.bedrock);
        let other = from != self.version || other_edition;
        let (_, t) = clipboard_for(self.version, self.bedrock, *lock(&self.pet_owner)).filter(|_| other)?;
        Some(ClipboardFit {
            from_version: from,
            to_version: self.version,
            from_name: cubit_registry::version_name(from).map(str::to_owned),
            legacy: clip.legacy(),
            changed: u32::try_from(t.changed).unwrap_or(u32::MAX),
            unknown: t
                .unknown
                .into_iter()
                .map(|(block, n)| UnknownBlock { block, positions: to_f64(n) })
                .collect(),
            data_changed: u32::try_from(t.data_changed).unwrap_or(u32::MAX),
            data_lost: t.data_lost.into_iter().map(|(what, n)| LostData { what, count: to_f64(n) }).collect(),
            converted: u32::try_from(t.converted).unwrap_or(u32::MAX),
            tamed: u32::try_from(t.tamed).unwrap_or(u32::MAX),
            converted_blocks: u32::try_from(t.converted_blocks).unwrap_or(u32::MAX),
            from_edition: if (self.bedrock) == other_edition { "java" } else { "bedrock" }.to_owned(),
            to_edition: if self.bedrock { "bedrock" } else { "java" }.to_owned(),
        })
    }

    /// Counts what pasting the clipboard would change, staging nothing.
    #[napi]
    pub fn preview_paste(&self, op: PasteOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(paste_operation(&op, self.version, self.bedrock, *lock(&self.pet_owner))?))
    }

    /// Stages a paste of the clipboard and records it in the history.
    #[napi]
    pub fn paste(&self, op: PasteOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(paste_operation(&op, self.version, self.bedrock, *lock(&self.pet_owner))?))
    }

    /// Names the player of this world whom tamed animals pasted from the
    /// other edition are given to: a Java player's UUID, or a Bedrock
    /// player's record key (as the player list names them); `None` for
    /// nobody, which leaves those that need an owner wild.
    #[napi]
    pub fn set_pet_owner(&self, player: Option<String>) -> Result<()> {
        let owner = match player {
            None => None,
            Some(key) if self.bedrock => {
                let folder = lock(&self.stage).world().to_path_buf();
                let world = cubit_bedrock::World::open(&folder).map_err(error)?;
                let p = world
                    .player(&key)
                    .map_err(error)?
                    .ok_or_else(|| error(format!("{key} is no player of this world")))?;
                Some(Owner::Bedrock(p.unique_id().ok_or_else(|| error(format!("{key} has no unique id")))?))
            }
            Some(uuid) => {
                let n = u128::from_str_radix(&uuid.replace('-', ""), 16)
                    .map_err(|_| error(format!("{uuid} is not a UUID")))?;
                // The four ints of a UUID, most significant first, as Java stores it.
                #[allow(clippy::cast_possible_truncation)]
                let ints = [
                    (n >> 96) as u32 as i32,
                    (n >> 64) as u32 as i32,
                    (n >> 32) as u32 as i32,
                    n as u32 as i32,
                ];
                Some(Owner::Java(ints))
            }
        };
        *lock(&self.pet_owner) = owner;
        Ok(())
    }

    /// Finds the blocks of a dimension any of `blocks` matches (each a
    /// block, with the properties that must match), in the staged world,
    /// within `region` where given; the nearest to `near` first.
    #[napi]
    pub fn find(
        &self,
        dimension_name: String,
        blocks: Vec<String>,
        region: Option<RegionSpec>,
        near: Vec<i32>,
    ) -> Result<AsyncTask<FindTask>> {
        if blocks.is_empty() {
            return Err(error("name a block to find"));
        }
        let mask = masks(Some(&blocks), self.version, &self.named(Some(&blocks))?)?
            .unwrap_or_else(|| Mask::new(Vec::new()));
        let near = match near.as_slice() {
            [x, y, z] => [*x, *y, *z],
            _ => return Err(error("where to look from is three numbers")),
        };
        Ok(AsyncTask::new(FindTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&dimension_name)?,
            mask,
            within: region.as_ref().map(|r| self::region(r, &self.wand)).transpose()?,
            near,
        }))
    }

    /// The smallest box holding the region's blocks that `blocks` names, or
    /// with none every block but air (WorldEdit's `//trim`).
    #[napi]
    pub fn trim(
        &self,
        dimension_name: String,
        region: RegionSpec,
        blocks: Option<Vec<String>>,
    ) -> Result<AsyncTask<TrimTask>> {
        Ok(AsyncTask::new(TrimTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&dimension_name)?,
            region: self::region(&region, &self.wand)?,
            mask: masks(
                blocks.as_ref().filter(|b| !b.is_empty()),
                self.version,
                &self.named(blocks.as_deref())?,
            )?,
        }))
    }

    /// Counts each block of a region of the staged world.
    #[napi]
    pub fn count(&self, dimension_name: String, region: RegionSpec) -> Result<AsyncTask<CountTask>> {
        Ok(AsyncTask::new(CountTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&dimension_name)?,
            region: self::region(&region, &self.wand)?,
        }))
    }

    /// Copies a region of the staged world into the clipboard.
    #[napi]
    pub fn copy(&self, dimension_name: String, region: RegionSpec) -> Result<AsyncTask<CopyTask>> {
        self.copy_task(dimension_name, &region, false)
    }

    /// Copies a region into the clipboard, then clears it (blocks to air,
    /// entities removed), as one operation of the history.
    #[napi]
    pub fn cut(&self, dimension_name: String, region: RegionSpec) -> Result<AsyncTask<CopyTask>> {
        self.copy_task(dimension_name, &region, true)
    }

    #[napi]
    pub fn undo(&self) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Undo)
    }

    #[napi]
    pub fn redo(&self) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Redo)
    }

    /// The history, oldest first.
    #[napi]
    pub fn history(&self) -> Vec<HistoryEntry> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        stage
            .history()
            .iter()
            .enumerate()
            .map(|(i, r)| HistoryEntry {
                name: r.summary.name.clone(),
                blocks: to_f64(r.summary.blocks),
                biomes: to_f64(r.summary.biomes),
                chunks: to_f64(r.summary.chunks),
                millis: to_f64(r.summary.millis),
                applied: i < stage.applied(),
            })
            .collect()
    }

    /// Writes the staged edits into the world, backed up first, and starts a
    /// new, empty stage. Fails while the game has the world open, and when
    /// the game changed a region file since its chunks were staged.
    #[napi]
    pub fn save(&self) -> AsyncTask<SaveTask> {
        AsyncTask::new(SaveTask { stage: self.stage.clone(), running: self.running.clone(), save: true })
    }

    /// Drops the staged edits and starts a new, empty stage.
    #[napi]
    pub fn discard(&self) -> AsyncTask<SaveTask> {
        AsyncTask::new(SaveTask { stage: self.stage.clone(), running: self.running.clone(), save: false })
    }
}

// ----- Objects: block entities and entities edited in place

/// Which object: a block entity by its block, or an entity by its UUID.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ObjectKeySpec {
    pub block: Option<Vec<i32>>,
    /// As `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
    pub uuid: Option<String>,
}

fn object_key(k: &ObjectKeySpec) -> Result<cubit_world::objects::ObjectKey> {
    use cubit_world::objects::ObjectKey;
    match (&k.block, &k.uuid) {
        (Some(b), None) => Ok(ObjectKey::Block(corner(b, "block")?)),
        (None, Some(u)) => cubit_world::players::parse_uuid(u)
            .map(ObjectKey::Entity)
            .ok_or_else(|| error(format!("{u} is not a UUID"))),
        _ => Err(error("an object is a block or an entity's UUID")),
    }
}

fn key_spec(k: cubit_world::objects::ObjectKey) -> ObjectKeySpec {
    match k {
        cubit_world::objects::ObjectKey::Block(b) => ObjectKeySpec { block: Some(b.to_vec()), uuid: None },
        cubit_world::objects::ObjectKey::Entity(u) => {
            ObjectKeySpec { block: None, uuid: Some(cubit_world::players::format_uuid(u)) }
        }
    }
}

/// An object as the Objects list shows it.
#[napi(object)]
#[derive(Debug)]
pub struct ObjectEntry {
    pub key: ObjectKeySpec,
    pub id: String,
    /// A block entity's block, an entity's feet.
    pub position: Vec<f64>,
    pub name: Option<String>,
    pub summary: String,
    pub tamed: bool,
    pub villager: bool,
    pub riders: u32,
    /// `mob`, `drop` or `thing`; absent for a block entity.
    pub group: Option<String>,
}

#[derive(Debug)]
pub struct ObjectsTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    region: Region,
}

impl Task for ObjectsTask {
    type Output = Vec<ObjectEntry>;
    type JsValue = Vec<ObjectEntry>;

    fn compute(&mut self) -> Result<Self::Output> {
        use cubit_world::objects::{EntityGroup, ObjectKey, entity_group};
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        let list = stage.objects(self.dimension, &self.region, &progress).map_err(error)?;
        Ok(list
            .into_iter()
            .map(|o| ObjectEntry {
                group: matches!(o.key, ObjectKey::Entity(_)).then(|| {
                    match entity_group(&o.id) {
                        EntityGroup::Mob => "mob",
                        EntityGroup::Drop => "drop",
                        EntityGroup::Thing => "thing",
                    }
                    .to_owned()
                }),
                key: key_spec(o.key),
                id: o.id,
                position: o.position.to_vec(),
                name: o.name,
                summary: o.summary,
                tamed: o.tamed,
                villager: o.villager,
                riders: u32::try_from(o.riders).unwrap_or(u32::MAX),
            })
            .collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// One side of a sign.
#[napi(object)]
#[derive(Debug)]
pub struct SignSideView {
    pub lines: Vec<crate::TextLineSpec>,
    /// A dye name, such as `black`.
    pub color: String,
    pub glowing: bool,
}

/// An entity's place and facing.
#[napi(object)]
#[derive(Debug)]
pub struct EntityPlaceView {
    pub position: Vec<f64>,
    /// Yaw and pitch in degrees.
    pub rotation: Vec<f64>,
}

/// A living entity's health and the most it has.
#[napi(object)]
#[derive(Debug)]
pub struct HealthView {
    pub value: f64,
    pub max: f64,
}

/// One of a spawner's numbers.
#[napi(object)]
#[derive(Debug)]
pub struct SpawnerValueView {
    /// As both games name it: `Delay`, `MinSpawnDelay` and so on.
    pub key: String,
    pub value: f64,
}

/// A spawner's mob (as Java names it where Java has it) and numbers.
#[napi(object)]
#[derive(Debug)]
pub struct SpawnerView {
    pub mob: Option<String>,
    pub values: Vec<SpawnerValueView>,
}

/// A Java stack as the editor shows it, in `container` (`container` or
/// `equipment`) at `slot` (a number or an equipment slot's name).
fn java_stack_info(
    container: &str,
    slot: String,
    stack: &cubit_nbt::Compound,
    dv: i32,
) -> crate::ItemStackInfo {
    crate::ItemStackInfo {
        container: container.into(),
        slot,
        id: stack.get_str("id").unwrap_or("").to_owned(),
        count: stack
            .get_i64("count")
            .or_else(|| stack.get_i64("Count"))
            .map_or(1.0, |n| to_f64(n.unsigned_abs())),
        extra: stack
            .get_compound("components")
            .or_else(|| stack.get_compound("tag"))
            .map(|e| e.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect())
            .unwrap_or_default(),
        details: (&cubit_world::item_data::read_details(stack, dv)).into(),
    }
}

/// A spawner's numbers as its record keeps them.
fn spawner_values(c: &cubit_nbt::Compound) -> Vec<SpawnerValueView> {
    use cubit_world::objects::spawner::{SpawnerKey, value};
    SpawnerKey::ALL
        .into_iter()
        .filter_map(|k| {
            value(c, k)
                .map(|v| SpawnerValueView { key: k.name().to_owned(), value: to_f64(v.unsigned_abs()) })
        })
        .collect()
}

/// One object's data as its editor shows it: the fields Cubit edits by
/// kind, and every tag as a tree.
#[napi(object)]
#[derive(Debug)]
pub struct ObjectView {
    pub key: ObjectKeySpec,
    pub id: String,
    /// The data version it is kept at: its chunk's.
    pub data_version: i32,
    pub name: Option<crate::TextLineSpec>,
    /// The name holds more than one style: `name` is its plain text.
    pub name_rich: bool,
    /// A container's slots, and the stacks in them (`slot` as a number).
    pub slots: Option<u32>,
    pub items: Vec<crate::ItemStackInfo>,
    pub loot_table: Option<String>,
    pub sign_front: Option<SignSideView>,
    /// From 1.20 on.
    pub sign_back: Option<SignSideView>,
    pub sign_waxed: Option<bool>,
    pub entity: Option<EntityPlaceView>,
    /// A living entity's health.
    pub health: Option<HealthView>,
    /// The slots of what a living entity wears and holds that the editor
    /// offers, by name; their stacks are in `items`, as container `equipment`.
    pub equipment: Option<Vec<String>>,
    pub spawner: Option<SpawnerView>,
    pub raw: crate::RawNodeInfo,
    /// Every tag in the game's notation.
    pub snbt: String,
    /// A Bedrock world's: names, lore and sign lines are plain text, the
    /// raw tree is the record as the game stores it.
    pub bedrock: bool,
}

#[derive(Debug)]
pub struct ObjectTask {
    stage: Arc<Mutex<Stage>>,
    dimension: Dimension,
    key: cubit_world::objects::ObjectKey,
    near: [i32; 3],
}

fn sign_side(c: &cubit_nbt::Compound, back: bool, dv: i32) -> SignSideView {
    use cubit_world::objects::sign_lines;
    let side = c.get_compound(if back { "back_text" } else { "front_text" });
    let color =
        side.and_then(|s| s.get_str("color")).or_else(|| c.get_str("Color")).unwrap_or("black").to_owned();
    let glowing =
        side.and_then(|s| s.get_i64("has_glowing_text")).or_else(|| c.get_i64("GlowingText")).unwrap_or(0)
            != 0;
    let mut lines: Vec<crate::TextLineSpec> = sign_lines(c, back, dv).iter().map(Into::into).collect();
    lines.resize_with(4, || crate::TextLineSpec {
        text: String::new(),
        color: None,
        bold: false,
        italic: true,
    });
    SignSideView { lines, color, glowing }
}

#[derive(Debug)]
pub struct PrepareGameWorldTask {
    stage: Arc<Mutex<Stage>>,
    dimension: Dimension,
    dest: std::path::PathBuf,
    centre: [i32; 2],
    chunks: Vec<(i32, i32)>,
    copy: bool,
}

impl Task for PrepareGameWorldTask {
    type Output = Vec<i32>;
    type JsValue = Vec<i32>;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let copied: &[(i32, i32)] = if self.copy { &self.chunks } else { &[] };
        stage.prepare_game_world(&self.dest, self.dimension, self.centre, copied).map_err(error)?;
        Ok(self.chunks.iter().flat_map(|&(x, z)| [x, z]).collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// One part of a chunk: `blocks`, `entities` or `poi`, its tags and its size compressed.
#[napi(object)]
#[derive(Debug)]
pub struct ChunkPart {
    pub part: String,
    pub root: crate::RawNodeInfo,
    pub bytes: f64,
}

/// A section's kinds, most first.
#[napi(object)]
#[derive(Debug)]
pub struct ChunkSection {
    pub y: i32,
    pub blocks: Vec<KindCount>,
    pub biomes: Vec<KindCount>,
}

#[napi(object)]
#[derive(Debug)]
pub struct ChunkDataView {
    pub parts: Vec<ChunkPart>,
    pub sections: Vec<ChunkSection>,
    /// Why its blocks do not read, where they do not.
    pub damage: Option<String>,
    /// Lowest and highest surface block.
    pub surface: Option<Vec<i32>>,
    pub data_version: Option<i32>,
    /// Its version's name, such as `1.21.11`.
    pub version: Option<String>,
    /// Of a Bedrock chunk, the number of its form.
    pub form: Option<i32>,
}

#[derive(Debug)]
pub struct ChunkDataTask {
    stage: Arc<Mutex<Stage>>,
    dimension: Dimension,
    at: (i32, i32),
}

impl Task for ChunkDataTask {
    type Output = Option<cubit_world::chunk_data::ChunkData>;
    type JsValue = Option<ChunkDataView>;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        stage.chunk_data(self.dimension, self.at.0, self.at.1).map_err(error)
    }

    #[allow(clippy::cast_precision_loss)] // A chunk is far below 2^53 bytes.
    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.map(|d| ChunkDataView {
            parts: d
                .parts
                .into_iter()
                .map(|p| (p.part.name(), p.tree, p.bytes))
                .chain(d.records.map(|(tree, bytes)| ("records", tree, bytes)))
                .map(|(part, tree, bytes)| ChunkPart {
                    part: part.to_owned(),
                    root: crate::raw_node_info(tree),
                    bytes: bytes as f64,
                })
                .collect(),
            form: d.form.and_then(|f| i32::try_from(f).ok()),
            sections: d
                .sections
                .into_iter()
                .map(|s| ChunkSection {
                    y: s.y,
                    blocks: s
                        .blocks
                        .into_iter()
                        .map(|(state, count)| KindCount { id: state.to_string(), count: f64::from(count) })
                        .collect(),
                    biomes: s
                        .biomes
                        .into_iter()
                        .map(|(id, count)| KindCount { id, count: f64::from(count) })
                        .collect(),
                })
                .collect(),
            damage: d.damage,
            surface: d.surface.map(|(lo, hi)| vec![lo, hi]),
            version: d.data_version.and_then(cubit_registry::version_name).map(str::to_owned),
            data_version: d.data_version,
        }))
    }
}

/// The land from above: each column's highest block, row by row from the
/// north-west, by its place in `blocks` (65535 for none), and its height.
#[napi(object)]
#[allow(missing_debug_implementations)] // Its arrays are typed arrays, which have none.
pub struct LandView {
    pub blocks: Vec<String>,
    pub cells: Uint16Array,
    pub heights: Int16Array,
}

#[derive(Debug)]
pub struct LandTask {
    stage: Arc<Mutex<Stage>>,
    dimension: Dimension,
    at: (i32, i32),
    radius: i32,
}

impl Task for LandTask {
    type Output = (Vec<String>, Vec<u16>, Vec<i16>);
    type JsValue = LandView;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        stage.land(self.dimension, self.at, self.radius).map_err(error)
    }

    fn resolve(&mut self, _env: Env, (blocks, cells, heights): Self::Output) -> Result<Self::JsValue> {
        Ok(LandView { blocks, cells: cells.into(), heights: heights.into() })
    }
}

/// One change to a chunk's stored data.
#[napi(object)]
#[derive(Debug)]
pub struct ChunkEditSpec {
    /// `raw_set`, `raw_add`, `raw_remove`, `block` or `biome`.
    pub kind: String,
    /// For the raw changes: `blocks`, `entities` or `poi`, the tag's path,
    /// a new tag's name in a compound, and the value in the game's notation.
    pub part: Option<String>,
    pub path: Option<Vec<String>>,
    pub raw_key: Option<String>,
    pub value: Option<String>,
    /// For `block` and `biome`: the section, and what becomes what.
    pub section: Option<i32>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[napi(object)]
#[derive(Debug)]
pub struct ChunkOperation {
    pub name: String,
    pub dimension: String,
    pub x: i32,
    pub z: i32,
    pub edits: Vec<ChunkEditSpec>,
}

fn chunk_edit(e: &ChunkEditSpec) -> Result<cubit_world::chunk_data::ChunkEdit> {
    use cubit_world::chunk_data::{ChunkEdit, Part};
    use cubit_world::raw_data::RawEdit;
    let missing = |what: &str| error(format!("the change names no {what}"));
    if let "block" | "biome" = e.kind.as_str() {
        let section = e.section.ok_or_else(|| missing("section"))?;
        let from = e.from.as_deref().ok_or_else(|| missing("kind to replace"))?;
        let to = e.to.as_deref().ok_or_else(|| missing("kind to put there"))?;
        return Ok(if e.kind == "block" {
            ChunkEdit::ReplaceBlock { section, from: parse_state(from)?, to: parse_state(to)? }
        } else {
            ChunkEdit::ReplaceBiome { section, from: from.to_owned(), to: to.to_owned() }
        });
    }
    let part = e.part.as_deref().and_then(Part::from_name).ok_or_else(|| missing("part of the chunk"))?;
    let path = e.path.clone().ok_or_else(|| missing("tag"))?;
    let value = || {
        cubit_nbt::snbt::parse(e.value.as_deref().ok_or_else(|| missing("value"))?)
            .map_err(|e| error(e.to_string()))
    };
    let file = String::new();
    Ok(ChunkEdit::Raw(
        part,
        match e.kind.as_str() {
            "raw_set" => RawEdit::Set { file, path, value: value()? },
            "raw_add" => RawEdit::Add { file, path, key: e.raw_key.clone(), value: value()? },
            "raw_remove" => RawEdit::Remove { file, path },
            other => return Err(error(format!("{other} is not a change to a chunk"))),
        },
    ))
}

impl Task for ObjectTask {
    type Output = Option<ObjectView>;
    type JsValue = Option<ObjectView>;

    fn compute(&mut self) -> Result<Self::Output> {
        use cubit_nbt::Tag;
        use cubit_world::objects::{SIGN_SIDES_FORM, container_slots, equipment, is_sign};
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((c, dv)) = stage.object(self.dimension, self.key, self.near).map_err(error)? else {
            return Ok(None);
        };
        if let Some(record) = cubit_world::objects::bedrock_record(&c) {
            let block = match self.key {
                cubit_world::objects::ObjectKey::Block(p) => {
                    stage.block_name(self.dimension, p).map_err(error)?
                }
                cubit_world::objects::ObjectKey::Entity(_) => None,
            };
            return Ok(Some(bedrock_view(self.key, &c, record, dv, block.as_deref())));
        }
        let id = c.get_str("id").unwrap_or("").to_owned();
        let (name, name_rich) = match c.get("CustomName") {
            Some(t) => {
                let (line, rich) = cubit_world::item_data::read_text_at(t, dv);
                (Some((&line).into()), rich)
            }
            None => (None, false),
        };
        let slots = container_slots(&id);
        let mut items: Vec<crate::ItemStackInfo> = c
            .get_list("Items")
            .into_iter()
            .flat_map(cubit_nbt::List::iter)
            .filter_map(Tag::as_compound)
            .map(|stack| {
                java_stack_info("container", stack.get_i64("Slot").unwrap_or(0).to_string(), stack, dv)
            })
            .collect();
        let world_version = stage.world_version();
        let is_entity = matches!(self.key, cubit_world::objects::ObjectKey::Entity(_));
        let living = is_entity && equipment::wears(&id, world_version);
        let gear = living.then(|| equipment::slots(&c, &id, dv));
        for (g, stack) in gear.iter().flatten() {
            if let Some(stack) = stack {
                items.push(java_stack_info("equipment", g.name().to_owned(), stack, dv));
            }
        }
        let health = living.then(|| equipment::health(&c)).flatten().map(|h| HealthView {
            value: f64::from(h),
            max: f64::from(equipment::max_health(&c, &id, world_version).unwrap_or(equipment::MOST_HEALTH)),
        });
        let spawner = cubit_world::objects::spawner::is_spawner(&c).then(|| SpawnerView {
            mob: cubit_world::objects::spawner::java_mob(&c).map(str::to_owned),
            values: spawner_values(&c),
        });
        let sign = is_sign(&id);
        let entity = matches!(self.key, cubit_world::objects::ObjectKey::Entity(_)).then(|| {
            let nums = |k: &str| -> Vec<f64> {
                c.get_list(k)
                    .map(|l| {
                        l.iter()
                            .map(|t| match t {
                                Tag::Double(v) => *v,
                                Tag::Float(v) => f64::from(*v),
                                _ => 0.0,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            EntityPlaceView { position: nums("Pos"), rotation: nums("Rotation") }
        });
        let root = Tag::Compound(c.clone());
        Ok(Some(ObjectView {
            key: key_spec(self.key),
            id,
            data_version: dv,
            name,
            name_rich,
            slots: slots.map(u32::from),
            items,
            loot_table: c.get_str("LootTable").map(str::to_owned),
            sign_front: sign.then(|| sign_side(&c, false, dv)),
            sign_back: (sign && dv >= SIGN_SIDES_FORM).then(|| sign_side(&c, true, dv)),
            sign_waxed: (sign && dv >= SIGN_SIDES_FORM).then(|| c.get_i64("is_waxed").unwrap_or(0) != 0),
            entity,
            health,
            equipment: gear.map(|g| g.into_iter().map(|(g, _)| g.name().to_owned()).collect()),
            spawner,
            raw: crate::raw_node_info(cubit_world::raw_data::raw_tree(&root)),
            snbt: cubit_nbt::snbt::to_snbt(&root),
            bedrock: false,
        }))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// A Bedrock world's object as its editor shows it: named by its kind, its
/// place and facing from the stage's wrapper, its name, a container's
/// stacks and a sign's sides from the record, and every tag of the record
/// as the game stores it.
fn bedrock_view(
    key: cubit_world::objects::ObjectKey,
    wrapper: &cubit_nbt::Compound,
    record: &cubit_nbt::Compound,
    dv: i32,
    block: Option<&str>,
) -> ObjectView {
    use cubit_nbt::Tag;
    use cubit_world::objects::bedrock;
    let nums = |k: &str| -> Vec<f64> {
        wrapper
            .get_list(k)
            .map(|l| {
                l.iter()
                    .map(|t| match t {
                        Tag::Double(v) => *v,
                        Tag::Float(v) => f64::from(*v),
                        _ => 0.0,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    // Bedrock draws a name, a lore line or a sign's line as given: plain, not in italics.
    let plain =
        |text: &str| crate::TextLineSpec { text: text.to_owned(), color: None, bold: false, italic: false };
    let side = |back: bool| {
        bedrock::sign_side(record, back).map(|(lines, color, glowing)| SignSideView {
            lines: lines.iter().map(|l| plain(l)).collect(),
            color,
            glowing,
        })
    };
    let sign = bedrock::is_sign(record);
    let entity = matches!(key, cubit_world::objects::ObjectKey::Entity(_));
    let gear = if entity { bedrock::gear(record) } else { Vec::new() };
    let root = Tag::Compound(record.clone());
    ObjectView {
        key: key_spec(key),
        id: cubit_world::objects::kind_of(wrapper, block),
        data_version: dv,
        name: record.get_str("CustomName").filter(|n| !n.is_empty()).map(plain),
        name_rich: false,
        slots: bedrock::container(record).map(|(_, n, _)| u32::from(n)),
        items: bedrock::stacks(record)
            .into_iter()
            .map(|s| ("container", s.slot.to_string(), s))
            .chain(gear.iter().filter_map(|(g, s)| s.clone().map(|s| ("equipment", g.name().to_owned(), s))))
            .map(|(container, slot, s)| crate::ItemStackInfo {
                container: container.into(),
                slot,
                id: s.id,
                count: to_f64(s.count.unsigned_abs()),
                extra: s.extra,
                details: (&s.details).into(),
            })
            .collect(),
        loot_table: record
            .get_str("LootTable")
            .map(|t| t.trim_start_matches("loot_tables/").trim_end_matches(".json").to_owned()),
        sign_front: if sign { side(false) } else { None },
        sign_back: if sign { side(true) } else { None },
        sign_waxed: sign.then(|| record.get_i64("IsWaxed").unwrap_or(0) != 0),
        entity: entity.then(|| EntityPlaceView { position: nums("Pos"), rotation: nums("Rotation") }),
        health: if entity { bedrock::health(record) } else { None }
            .map(|(value, max)| HealthView { value: f64::from(value), max: f64::from(max) }),
        equipment: (!gear.is_empty()).then(|| gear.iter().map(|(g, _)| g.name().to_owned()).collect()),
        spawner: cubit_world::objects::spawner::is_spawner(record).then(|| SpawnerView {
            mob: cubit_world::objects::spawner::bedrock_mob(record),
            values: spawner_values(record),
        }),
        raw: crate::raw_node_info(cubit_world::raw_data::raw_tree(&root)),
        snbt: cubit_nbt::snbt::to_snbt(&root),
        bedrock: true,
    }
}

/// One change to an object.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ObjectEditSpec {
    /// `name`, `set_item`, `item_count`, `item_details`, `remove_item`,
    /// `sign_lines`, `sign_color`, `sign_glowing`, `sign_waxed`,
    /// `position`, `rotation`, `raw_set`, `raw_add` or `raw_remove`.
    pub kind: String,
    /// For `name`: the name, absent takes it away.
    pub text: Option<crate::TextLineSpec>,
    pub slot: Option<u32>,
    /// For `set_item`: the item.
    pub id: Option<String>,
    pub count: Option<u32>,
    pub details: Option<crate::DetailsSpec>,
    /// For a sign: the back side.
    pub back: Option<bool>,
    pub lines: Option<Vec<crate::TextLineSpec>>,
    /// For `sign_color`: a dye name.
    pub color: Option<String>,
    /// For `sign_glowing` and `sign_waxed`.
    pub on: Option<bool>,
    /// For `position` (x, y, z) and `rotation` (yaw, pitch).
    pub numbers: Option<Vec<f64>>,
    /// For the raw changes: the tag's path from the object's compound, the
    /// new tag's name (adding to a compound), and the value in the game's notation.
    pub path: Option<Vec<String>>,
    pub raw_key: Option<String>,
    pub value: Option<String>,
    /// For a slot of what an entity wears and holds, in place of `slot`:
    /// `head`, `chest`, `legs`, `feet`, `body`, `mainhand`, `offhand`.
    pub gear: Option<String>,
    /// For `spawner_value`: `Delay`, `MinSpawnDelay`, `MaxSpawnDelay`,
    /// `SpawnCount`, `MaxNearbyEntities`, `RequiredPlayerRange` or `SpawnRange`.
    pub spawner_key: Option<String>,
}

#[allow(clippy::cast_possible_truncation)] // Angles and health are kept as floats by the game.
fn object_edit(e: &ObjectEditSpec) -> Result<cubit_world::objects::ObjectEdit> {
    use cubit_world::objects::ObjectEdit;
    use cubit_world::raw_data::RawEdit;
    let slot = || -> Result<cubit_world::objects::Slot> {
        use cubit_world::objects::{Gear, Slot};
        match &e.gear {
            Some(g) => {
                Gear::from_name(g).map(Slot::Equipment).ok_or_else(|| error(format!("{g} is not a slot")))
            }
            None => e
                .slot
                .and_then(|s| u8::try_from(s).ok())
                .map(Slot::Container)
                .ok_or_else(|| error("the change names a slot")),
        }
    };
    let count = || {
        e.count.and_then(|c| u8::try_from(c).ok()).ok_or_else(|| error("the change names a count up to 99"))
    };
    let back = e.back.unwrap_or(false);
    let on = || e.on.ok_or_else(|| error("the change says on or off"));
    let nums = |n: usize| {
        e.numbers
            .clone()
            .filter(|v| v.len() == n)
            .ok_or_else(|| error(format!("the change gives {n} numbers")))
    };
    let path = || e.path.clone().ok_or_else(|| error("a raw change names its tag"));
    let value = || {
        let text = e.value.clone().unwrap_or_default();
        cubit_nbt::snbt::parse(&text).map_err(|why| error(format!("{text}: {why}")))
    };
    Ok(match e.kind.as_str() {
        "name" => ObjectEdit::Name(e.text.clone().map(Into::into)),
        "set_item" => ObjectEdit::SetItem {
            slot: slot()?,
            id: e.id.clone().ok_or_else(|| error("the change names an item"))?,
            count: count()?,
        },
        "item_count" => ObjectEdit::ItemCount { slot: slot()?, count: count()? },
        "item_details" => ObjectEdit::ItemDetails {
            slot: slot()?,
            details: crate::details_edit(
                e.details.as_ref().ok_or_else(|| error("the change says what of the item changes"))?,
            )?,
        },
        "remove_item" => ObjectEdit::RemoveItem { slot: slot()? },
        "sign_lines" => ObjectEdit::SignLines {
            back,
            lines: e
                .lines
                .clone()
                .ok_or_else(|| error("the change gives the lines"))?
                .into_iter()
                .map(Into::into)
                .collect(),
        },
        "sign_color" => ObjectEdit::SignColor {
            back,
            color: e.color.clone().ok_or_else(|| error("the change names a dye"))?,
        },
        "sign_glowing" => ObjectEdit::SignGlowing { back, glowing: on()? },
        "sign_waxed" => ObjectEdit::SignWaxed(on()?),
        "position" => {
            let v = nums(3)?;
            ObjectEdit::Position([v[0], v[1], v[2]])
        }
        "rotation" => {
            let v = nums(2)?;
            ObjectEdit::Rotation([v[0] as f32, v[1] as f32])
        }
        "raw_set" => {
            ObjectEdit::Raw(vec![RawEdit::Set { file: String::new(), path: path()?, value: value()? }])
        }
        "raw_add" => ObjectEdit::Raw(vec![RawEdit::Add {
            file: String::new(),
            path: path()?,
            key: e.raw_key.clone(),
            value: value()?,
        }]),
        "raw_remove" => ObjectEdit::Raw(vec![RawEdit::Remove { file: String::new(), path: path()? }]),
        "health" => ObjectEdit::Health(nums(1)?[0] as f32),
        "spawner_mob" => ObjectEdit::SpawnerMob(e.id.clone().ok_or_else(|| error("the change names a mob"))?),
        "spawner_value" => {
            let name = e.spawner_key.clone().unwrap_or_default();
            let key = cubit_world::objects::SpawnerKey::from_name(&name)
                .ok_or_else(|| error(format!("{name} is not a spawner's number")))?;
            let v = nums(1)?[0];
            if v.fract() != 0.0 || !(0.0..=f64::from(i16::MAX)).contains(&v) {
                return Err(error(format!("{} is a whole number from 0 to 32767", key.name())));
            }
            ObjectEdit::SpawnerValue { key, value: v as i16 }
        }
        other => return Err(error(format!("{other} is not a change to an object"))),
    })
}

/// Changes to one object, staged as one operation.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ObjectOperation {
    pub name: String,
    pub dimension: String,
    pub key: ObjectKeySpec,
    /// A block where the object is now: an entity is looked for in its chunk.
    pub near: Vec<i32>,
    pub edits: Vec<ObjectEditSpec>,
}

/// Removing the region's entities by kind.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct RemoveEntitiesOperation {
    pub name: String,
    pub dimension: String,
    pub region: RegionSpec,
    pub mobs: bool,
    pub drops: bool,
    pub things: bool,
    pub kinds: Option<Vec<String>>,
    pub keep_named: bool,
    pub keep_tamed: bool,
    pub keep_villagers: bool,
}

/// How many of one kind.
#[napi(object)]
#[derive(Debug)]
pub struct KindCount {
    pub id: String,
    pub count: f64,
}

#[derive(Debug)]
pub struct RemovalCountsTask {
    stage: Arc<Mutex<Stage>>,
    running: Running,
    dimension: Dimension,
    region: Region,
    filter: cubit_world::objects::RemoveFilter,
}

impl Task for RemovalCountsTask {
    type Output = Vec<KindCount>;
    type JsValue = Vec<KindCount>;

    fn compute(&mut self) -> Result<Self::Output> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_guard, progress) = RunningGuard::start(&self.running);
        let counts =
            stage.removal_counts(self.dimension, &self.region, &self.filter, &progress).map_err(error)?;
        Ok(counts.into_iter().map(|(id, n)| KindCount { id, count: to_f64(n) }).collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

fn remove_filter(op: &RemoveEntitiesOperation) -> cubit_world::objects::RemoveFilter {
    cubit_world::objects::RemoveFilter {
        mobs: op.mobs,
        drops: op.drops,
        things: op.things,
        kinds: op.kinds.clone().filter(|k| !k.is_empty()),
        keep_named: op.keep_named,
        keep_tamed: op.keep_tamed,
        keep_villagers: op.keep_villagers,
    }
}

#[napi]
impl Editor {
    /// The block entities and entities of a region, as the stage has it now.
    #[napi]
    pub fn objects(&self, dimension_name: String, region: RegionSpec) -> Result<AsyncTask<ObjectsTask>> {
        Ok(AsyncTask::new(ObjectsTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&dimension_name)?,
            region: self::region(&region, &self.wand)?,
        }))
    }

    /// One object as its editor shows it; null where it is not there any more.
    #[napi]
    pub fn object(
        &self,
        dimension_name: String,
        key: ObjectKeySpec,
        near: Vec<i32>,
    ) -> Result<AsyncTask<ObjectTask>> {
        Ok(AsyncTask::new(ObjectTask {
            stage: self.stage.clone(),
            dimension: dimension(&dimension_name)?,
            key: object_key(&key)?,
            near: corner(&near, "near")?,
        }))
    }

    /// The block at a position as the stage has it now, with each property
    /// and the values it takes; absent where no chunk holds one.
    #[napi]
    pub fn block_state(&self, dimension_name: String, at: Vec<i32>) -> Result<Option<BlockStateView>> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = stage.block_state(dimension(&dimension_name)?, corner(&at, "at")?).map_err(error)?;
        Ok(found.map(|(state, version)| {
            let info = cubit_registry::blocks(version).get(state.name.as_str());
            let properties = state
                .properties
                .iter()
                .map(|(name, value)| BlockProperty {
                    name: name.clone(),
                    value: value.clone(),
                    values: info.and_then(|i| i.properties.iter().find(|(n, _)| n == name)).map_or_else(
                        || vec![value.clone()],
                        |(_, v)| v.iter().map(|v| (*v).to_owned()).collect(),
                    ),
                })
                .collect();
            BlockStateView { id: state.name, properties }
        }))
    }

    /// Checks changes to an object and makes the operation that stages them.
    fn object_operation(&self, op: &ObjectOperation) -> Result<Operation> {
        let dim = dimension(&op.dimension)?;
        let key = object_key(&op.key)?;
        let near = corner(&op.near, "near")?;
        let edits = op.edits.iter().map(object_edit).collect::<Result<Vec<_>>>()?;
        if edits.is_empty() {
            return Err(error("there is no change to make"));
        }
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut data, dv) = stage
            .object(dim, key, near)
            .map_err(error)?
            .ok_or_else(|| error("that object is not there any more"))?;
        cubit_world::objects::apply_edits(&mut data, &edits, dv, stage.world_version()).map_err(error)?;
        Ok(Operation::set_object(op.name.clone(), dim, key, near, data))
    }

    /// Counts what changing an object would change.
    #[napi]
    pub fn preview_object(&self, op: ObjectOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.object_operation(&op)?))
    }

    /// Stages changes to an object as one operation.
    #[napi]
    pub fn edit_object(&self, op: ObjectOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.object_operation(&op)?))
    }

    /// Makes `dest` a world for the game's server of this world's version
    /// ([`cubit_world::game_world`]): the spawn in the middle of the region,
    /// and with `copy`, the region's chunks as staged. Returns the chunks of
    /// the region, as x, z pairs, for the server to generate or load.
    #[napi]
    pub fn prepare_game_world(
        &self,
        dimension_name: String,
        dest: String,
        region_spec: RegionSpec,
        copy: bool,
    ) -> Result<AsyncTask<PrepareGameWorldTask>> {
        let region = region(&region_spec, &self.wand)?;
        let bounds = region.bounds().ok_or_else(|| error("the selection holds no blocks"))?;
        let chunks: Vec<(i32, i32)> =
            bounds.chunks().filter(|&(x, z)| !region.chunk_test(x, z).is_empty()).collect();
        let centre =
            [(bounds.min[0] + bounds.max[0]).div_euclid(2), (bounds.min[2] + bounds.max[2]).div_euclid(2)];
        Ok(AsyncTask::new(PrepareGameWorldTask {
            stage: self.stage.clone(),
            dimension: dimension(&dimension_name)?,
            dest: dest.into(),
            centre,
            chunks,
            copy,
        }))
    }

    /// Everything stored of one chunk as the stage has it now; null where
    /// the game has not generated it.
    #[napi]
    pub fn chunk_data(&self, dimension_name: String, cx: i32, cz: i32) -> Result<AsyncTask<ChunkDataTask>> {
        Ok(AsyncTask::new(ChunkDataTask {
            stage: self.stage.clone(),
            dimension: dimension(&dimension_name)?,
            at: (cx, cz),
        }))
    }

    /// The land from above around a chunk, `radius` chunks to every side.
    #[napi]
    pub fn land(&self, dimension_name: String, cx: i32, cz: i32, radius: u32) -> Result<AsyncTask<LandTask>> {
        if radius > 16 {
            return Err(error("the land is shown up to 16 chunks to every side"));
        }
        Ok(AsyncTask::new(LandTask {
            stage: self.stage.clone(),
            dimension: dimension(&dimension_name)?,
            at: (cx, cz),
            radius: i32::try_from(radius).unwrap_or(0),
        }))
    }

    /// Stages changes to what is stored of one chunk as one operation.
    #[napi]
    pub fn edit_chunk(&self, op: ChunkOperation) -> Result<AsyncTask<EditTask>> {
        let edits = op.edits.iter().map(chunk_edit).collect::<Result<Vec<_>>>()?;
        if edits.is_empty() {
            return Err(error("there is no change to make"));
        }
        let op = Operation::chunk_data(op.name, dimension(&op.dimension)?, (op.x, op.z), edits);
        self.task(Step::Apply(op))
    }

    /// How many of each kind removing would take.
    #[napi]
    pub fn removal_counts(&self, op: RemoveEntitiesOperation) -> Result<AsyncTask<RemovalCountsTask>> {
        Ok(AsyncTask::new(RemovalCountsTask {
            stage: self.stage.clone(),
            running: self.running.clone(),
            dimension: dimension(&op.dimension)?,
            region: self::region(&op.region, &self.wand)?,
            filter: remove_filter(&op),
        }))
    }

    fn remove_operation(&self, op: &RemoveEntitiesOperation) -> Result<Operation> {
        Operation::remove_entities(
            op.name.clone(),
            dimension(&op.dimension)?,
            self::region(&op.region, &self.wand)?,
            remove_filter(op),
        )
        .ok_or_else(|| error("the region holds no blocks"))
    }

    /// Counts what removing entities would change.
    #[napi]
    pub fn preview_remove_entities(&self, op: RemoveEntitiesOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Preview(self.remove_operation(&op)?))
    }

    /// Stages removing the region's entities by kind.
    #[napi]
    pub fn remove_entities(&self, op: RemoveEntitiesOperation) -> Result<AsyncTask<EditTask>> {
        self.task(Step::Apply(self.remove_operation(&op)?))
    }
}
