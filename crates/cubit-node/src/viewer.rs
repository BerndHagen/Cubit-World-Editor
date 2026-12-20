//! The 3D viewer's link to the Rust core: assets, meshing and chunk reading.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use cubit_assets::{Archive, Assets};
use cubit_chunk::BlockState;
use cubit_datafix::numeric::Era;
use cubit_mesh::{IconLayer, Mesher, PaletteIcon, PickOptions, ViewChunk, WorldSource};
use cubit_world::Dimension;
use cubit_world::clipboard::{Clipboard, is_air};
use cubit_world::structure;
use cubit_world::transform::{Mirror, Rotation, Transform};
use napi::bindgen_prelude::*;
use napi_derive::napi;

fn error(e: impl std::fmt::Display) -> Error {
    Error::new(Status::GenericFailure, e.to_string())
}

/// A world opened for viewing: its block region folder and the game assets
/// to draw it with.
#[napi]
#[derive(Debug)]
pub struct Viewer {
    mesher: Arc<Mesher>,
    source: Arc<WorldSource>,
    /// The world's data version, which picks its creative inventory tabs.
    data_version: i32,
    /// For a world of before 1.13 that Cubit edits: which Minecraft it is of.
    era: Option<Era>,
}

/// The texture array: layer size, layer count, and each mipmap level with
/// every layer's RGBA one after another.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct ViewerTextures {
    pub size: u32,
    pub layers: u32,
    pub levels: Vec<Buffer>,
}

/// A texture of a palette icon, with its tint as RGB where the game tints it.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PaletteLayer {
    pub texture: u32,
    pub tint: Option<u32>,
}

/// A block of the palette and how to draw its icon: `cube` from `top`,
/// `south` and `east`, `flat` from `flat`, `picture` as `picture` holds it, or `none`.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct PaletteEntry {
    pub id: String,
    /// The state the icon shows, such as `minecraft:oak_log[axis=y]`.
    pub state: String,
    pub kind: String,
    pub top: Vec<PaletteLayer>,
    pub south: Vec<PaletteLayer>,
    pub east: Vec<PaletteLayer>,
    pub flat: Vec<PaletteLayer>,
    /// 64 x 64 RGBA, for an item or block the game draws with a shape of its own code.
    pub picture: Option<Buffer>,
    /// The game's block tags that hold it, such as `minecraft:logs`.
    pub tags: Vec<String>,
}

/// A tab of the game's creative inventory: its blocks as indices into the
/// palette's blocks, in the order the game shows them.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PaletteTab {
    /// Such as `minecraft:building_blocks`.
    pub id: String,
    /// Such as "Building Blocks".
    pub name: String,
    pub blocks: Vec<u32>,
}

/// The version's features, structures and structure templates, by id.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct WorldgenList {
    pub features: Vec<String>,
    pub structures: Vec<String>,
    pub templates: Vec<String>,
}

/// The palette: every block of the world's version, and the creative
/// inventory's tabs that hold any of them.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct Palette {
    pub blocks: Vec<PaletteEntry>,
    pub tabs: Vec<PaletteTab>,
}

fn layers(l: &[IconLayer]) -> Vec<PaletteLayer> {
    l.iter().map(|l| PaletteLayer { texture: l.texture, tint: l.tint }).collect()
}

#[derive(Debug)]
pub struct PaletteTask(Arc<Mesher>, i32, Option<Era>);

impl Task for PaletteTask {
    type Output = Palette;
    type JsValue = Palette;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut tags = self.0.assets().block_tags().map_err(error)?;
        let blocks: Vec<PaletteEntry> = self
            .0
            .palette()
            .into_iter()
            .filter(|b| self.2.is_none_or(|era| era.number(&b.state).is_some()))
            .map(|b| {
                let mut entry = PaletteEntry {
                    tags: tags.remove(&b.id).unwrap_or_default(),
                    id: b.id,
                    state: b.state.to_string(),
                    kind: "none".into(),
                    top: Vec::new(),
                    south: Vec::new(),
                    east: Vec::new(),
                    flat: Vec::new(),
                    picture: None,
                };
                match b.icon {
                    PaletteIcon::Cube { top, south, east } => {
                        entry.kind = "cube".into();
                        entry.top = layers(&top);
                        entry.south = layers(&south);
                        entry.east = layers(&east);
                    }
                    PaletteIcon::Flat(l) => {
                        entry.kind = "flat".into();
                        entry.flat = layers(&l);
                    }
                    PaletteIcon::Picture(p) => {
                        entry.kind = "picture".into();
                        entry.picture = Some(p.rgba.into());
                    }
                    PaletteIcon::None => {}
                }
                entry
            })
            .collect();
        let index: std::collections::HashMap<&str, u32> = blocks
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), u32::try_from(i).unwrap_or(u32::MAX)))
            .collect();
        // The tabs that place any block of the palette; a block the palette
        // lacks (from a newer version of the table) is left out.
        let tabs = cubit_registry::creative_tabs(self.1)
            .iter()
            .map(|t| PaletteTab {
                id: t.id.to_owned(),
                name: t.name.to_owned(),
                blocks: t.blocks.iter().filter_map(|b| index.get(b).copied()).collect(),
            })
            .filter(|t| !t.blocks.is_empty())
            .collect();
        Ok(Palette { blocks, tabs })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// The most blocks a paste preview shows: about 4 million (256 x 256 x 64).
const PREVIEW_MAX: u64 = 1 << 22;

#[derive(Debug)]
pub struct PreviewTask {
    mesher: Arc<Mesher>,
    /// The world's data version, which the clipboard is translated to.
    data_version: i32,
    /// A Bedrock world, whose entities the clipboard's are made like.
    bedrock: bool,
    transform: Transform,
}

impl Task for PreviewTask {
    type Output = Option<Vec<u8>>;
    type JsValue = Option<Buffer>;

    /// The clipboard turned and mirrored as meshes, in a frame of its own:
    /// the pasted box's lowest corner at 0, 0, 0, columns numbered from 0.
    /// The same batch format as [`Viewer::mesh`]. `None` without a
    /// clipboard, or for one too large to show.
    fn compute(&mut self) -> Result<Self::Output> {
        let Some((clip, _)) = crate::editor::clipboard_for(self.data_version, self.bedrock, None) else {
            return Ok(None);
        };
        let size = clip.size();
        if size.iter().map(|&s| u64::from(s)).product::<u64>() > PREVIEW_MAX {
            return Ok(None);
        }
        Ok(Some(mesh_clip(&self.mesher, &clip, self.transform)))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.map(Buffer::from))
    }
}

/// A structure file drawn for a library: what [`Viewer::structure_preview`] gives.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct StructurePreview {
    /// The blocks as meshes in the world's version, in the batch format of
    /// [`Viewer::mesh`]; absent when there are none or the box is too large.
    pub mesh: Option<Buffer>,
    /// The box's size in blocks along x, y and z.
    pub size: Vec<u32>,
    /// Where its blocks other than air are, as the lowest corner and the
    /// highest plus one along x, y and z: what a picture frames. Absent
    /// without such blocks.
    pub content: Option<Vec<i32>>,
    /// Blocks other than air.
    pub blocks: f64,
    /// The data version the file was saved by.
    pub data_version: i32,
    /// Kinds of block this world's version does not have, left out of the picture.
    pub unknown: u32,
    /// True when the box holds more than [`PREVIEW_MAX`] positions and was not meshed.
    pub too_large: bool,
    /// How many times smaller than the file the picture's blocks are along
    /// each axis: 1, or more for a box too large to draw whole
    /// ([`Clipboard::reduced`]).
    pub scale: u32,
}

#[derive(Debug)]
pub struct StructurePreviewTask {
    mesher: Arc<Mesher>,
    data_version: i32,
    bedrock: bool,
    path: PathBuf,
}

#[derive(Debug)]
pub struct StructurePreviewOutput {
    mesh: Option<Vec<u8>>,
    size: [u32; 3],
    content: Option<[i32; 6]>,
    blocks: u64,
    data_version: i32,
    unknown: usize,
    too_large: bool,
    scale: u32,
}

/// The smallest factor that brings a box of `size` within [`PREVIEW_MAX`] positions.
fn reduction(size: [u32; 3]) -> u32 {
    (1..=u32::MAX)
        .find(|&f| size.iter().map(|&s| u64::from(s.div_ceil(f))).product::<u64>() <= PREVIEW_MAX)
        .unwrap_or(u32::MAX)
}

impl Task for StructurePreviewTask {
    type Output = StructurePreviewOutput;
    type JsValue = StructurePreview;

    fn compute(&mut self) -> Result<Self::Output> {
        let bytes = std::fs::read(&self.path)
            .map_err(|e| error(format!("{} cannot be read: {e}", self.path.display())))?;
        let clip = structure::read(&bytes).map_err(error)?;
        let size = clip.size();
        let (blocks, _) = clip.counts();
        let data_version = clip.data_version();
        // A box too large to mesh whole is drawn smaller: every file gets its picture.
        let scale = reduction(size);
        let clip = if scale > 1 { clip.reduced(scale) } else { clip };
        // In the world's version, as a paste would put it: its textures draw it.
        let (fitted, translation) = clip.for_world(self.data_version, self.bedrock, None);
        // In the mesh's frame, which a reduced copy shrinks too.
        let content = content_bounds(&fitted);
        let mesh = (blocks > 0).then(|| {
            mesh_clip(&self.mesher, &fitted, Transform::new(Rotation::from_quarters(0), Mirror::None))
        });
        Ok(StructurePreviewOutput {
            mesh,
            size,
            content,
            blocks,
            data_version,
            unknown: translation.unknown.len(),
            too_large: false,
            scale,
        })
    }

    fn resolve(&mut self, _env: Env, o: Self::Output) -> Result<Self::JsValue> {
        Ok(StructurePreview {
            mesh: o.mesh.map(Buffer::from),
            size: o.size.to_vec(),
            content: o.content.map(|c| c.to_vec()),
            blocks: crate::editor::to_f64(o.blocks),
            data_version: o.data_version,
            unknown: u32::try_from(o.unknown).unwrap_or(u32::MAX),
            too_large: o.too_large,
            scale: o.scale,
        })
    }
}

/// The box around `clip`'s blocks other than air: lowest corner, then
/// highest plus one; `None` without any.
fn content_bounds(clip: &Clipboard) -> Option<[i32; 6]> {
    let air: Vec<bool> = clip.palette().iter().map(is_air).collect();
    let [sx, sy, sz] = clip.size().map(|v| i32::try_from(v).unwrap_or(i32::MAX));
    let mut b = [i32::MAX, i32::MAX, i32::MAX, i32::MIN, i32::MIN, i32::MIN];
    for y in 0..sy {
        for z in 0..sz {
            for x in 0..sx {
                let Some(i) = clip.palette_index([x, y, z]) else { continue };
                if air[i] {
                    continue;
                }
                b = [
                    b[0].min(x),
                    b[1].min(y),
                    b[2].min(z),
                    b[3].max(x + 1),
                    b[4].max(y + 1),
                    b[5].max(z + 1),
                ];
            }
        }
    }
    (b[3] > b[0]).then_some(b)
}

/// `clip` turned and mirrored by `t` as meshes, in a frame of its own: the
/// box's lowest corner at 0, 0, 0, columns numbered from 0. The same batch
/// format as [`Viewer::mesh`]. The caller keeps the size within
/// [`PREVIEW_MAX`].
fn mesh_clip(mesher: &Mesher, clip: &Clipboard, t: Transform) -> Vec<u8> {
    let size = clip.size();
    let out = t.size(size);
    let inverse = t.inverse();
    let states: Vec<BlockState> = clip.palette().iter().map(|s| t.state(s)).collect();
    let span = |n: u32| i32::try_from(n.div_ceil(16)).unwrap_or(0);
    let (nx, ny, nz) = (span(out[0]), span(out[1]), span(out[2]));
    let limit = out.map(|v| i32::try_from(v).unwrap_or(i32::MAX));
    let column = |cx: i32, cz: i32| -> ViewChunk {
        let mut sections = Vec::new();
        for sy in 0..ny {
            // Air first; the copy's states as the section meets them.
            let mut palette = vec![BlockState::new("minecraft:air")];
            let mut local: Vec<Option<u16>> = vec![None; states.len()];
            let mut indices = vec![0u16; 4096];
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let target = [cx * 16 + x, sy * 16 + y, cz * 16 + z];
                        if (0..3).any(|i| target[i] >= limit[i]) {
                            continue;
                        }
                        let Some(i) = clip.palette_index(inverse.in_box(target, size)) else { continue };
                        let id = *local[i].get_or_insert_with(|| {
                            palette.push(states[i].clone());
                            u16::try_from(palette.len() - 1).unwrap_or(0)
                        });
                        indices[usize::try_from((y * 16 + z) * 16 + x).unwrap_or(0)] = id;
                    }
                }
            }
            sections.push((sy, palette, indices));
        }
        ViewChunk::from_blocks(sections)
    };
    let positions: Vec<(i32, i32)> = (0..nz).flat_map(|z| (0..nx).map(move |x| (x, z))).collect();
    let chunks: Vec<Arc<ViewChunk>> = parallel_map(&positions, |&(x, z)| Arc::new(column(x, z)));
    let at = |x: i32, z: i32| -> Option<Arc<ViewChunk>> {
        if x < 0 || z < 0 || x >= nx || z >= nz {
            return None;
        }
        chunks.get(usize::try_from(z * nx + x).ok()?).cloned()
    };
    let meshes: Vec<Vec<u8>> = parallel_map(&positions, |&(cx, cz)| {
        let around: [Option<Arc<ViewChunk>>; 9] = std::array::from_fn(|i| {
            let i = i32::try_from(i).unwrap_or(0);
            at(cx + i % 3 - 1, cz + i / 3 - 1)
        });
        mesher.mesh(&around, cx, cz).to_bytes()
    });
    let mut bytes = Vec::new();
    for ((x, z), mesh) in positions.iter().zip(meshes) {
        bytes.extend_from_slice(&x.to_le_bytes());
        bytes.extend_from_slice(&z.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(mesh.len()).unwrap_or(0).to_le_bytes());
        bytes.extend_from_slice(&mesh);
    }
    bytes
}

/// `f` over the items on all cores, results in the items' order.
fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads =
        std::thread::available_parallelism().map_or(4, std::num::NonZero::get).min(items.len().max(1));
    let next = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<R>>> = items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    *slots[i].lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(r);
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|s| s.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner))
        .collect()
}

/// The item icons of a game version: each item as the palette draws it,
/// and the texture array's first level they draw from.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct ItemIcons {
    /// Texture size in pixels: `level0` holds layers of `size` x `size` RGBA.
    pub size: u32,
    pub level0: Buffer,
    /// One per item asked, in the same order; `kind` is `none` for an item
    /// these game files cannot draw.
    pub icons: Vec<PaletteEntry>,
}

/// The mesher item icons were last drawn with, kept so a page showing
/// items draws them again without loading the textures again.
static ITEM_MESHER: Mutex<Option<Arc<Mesher>>> = Mutex::new(None);

#[derive(Debug)]
pub struct ItemIconsTask {
    jars: Vec<PathBuf>,
    ids: Vec<String>,
}

impl Task for ItemIconsTask {
    type Output = ItemIcons;
    type JsValue = ItemIcons;

    fn compute(&mut self) -> Result<Self::Output> {
        let mesher = mesher_for(&self.jars)?;
        *ITEM_MESHER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(mesher.clone());
        let icons: Vec<PaletteEntry> = self
            .ids
            .iter()
            .map(|id| {
                let mut entry = PaletteEntry {
                    id: id.clone(),
                    state: id.clone(),
                    kind: "none".into(),
                    top: Vec::new(),
                    south: Vec::new(),
                    east: Vec::new(),
                    flat: Vec::new(),
                    picture: None,
                    tags: Vec::new(),
                };
                match mesher.item_icon(id) {
                    PaletteIcon::Cube { top, south, east } => {
                        entry.kind = "cube".into();
                        entry.top = layers(&top);
                        entry.south = layers(&south);
                        entry.east = layers(&east);
                    }
                    PaletteIcon::Flat(l) => {
                        entry.kind = "flat".into();
                        entry.flat = layers(&l);
                    }
                    PaletteIcon::Picture(p) => {
                        entry.kind = "picture".into();
                        entry.picture = Some(p.rgba.into());
                    }
                    PaletteIcon::None => {}
                }
                entry
            })
            .collect();
        // After the icons: their textures joined the array.
        let array = mesher.assets().texture_array();
        let level0 = array.mip_levels().into_iter().next().unwrap_or_default();
        Ok(ItemIcons { size: array.size, level0: Buffer::from(level0), icons })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Item icons drawn from the game's own files in `jars`, never downloaded.
#[napi]
pub fn item_icons(jars: Vec<String>, ids: Vec<String>) -> AsyncTask<ItemIconsTask> {
    AsyncTask::new(ItemIconsTask { jars: jars.into_iter().map(PathBuf::from).collect(), ids })
}

/// Meshers by their jars, kept while any viewer uses one: the library's
/// preview and the 3D view of a world of the same version share theirs, so
/// the block textures load once.
static MESHERS: Mutex<Vec<(Vec<PathBuf>, Weak<Mesher>)>> = Mutex::new(Vec::new());

fn mesher_for(jars: &[PathBuf]) -> Result<Arc<Mesher>> {
    // Held while loading, so two viewers of the same jars load them once.
    let mut meshers = MESHERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    meshers.retain(|(_, m)| m.strong_count() > 0);
    if let Some(m) = meshers.iter().find(|(j, _)| j == jars).and_then(|(_, m)| m.upgrade()) {
        return Ok(m);
    }
    let archives =
        jars.iter().map(|j| Archive::open(j)).collect::<std::result::Result<Vec<_>, _>>().map_err(error)?;
    let mesher = Arc::new(Mesher::new(Arc::new(Assets::with_archives(archives))).map_err(error)?);
    meshers.push((jars.to_vec(), Arc::downgrade(&mesher)));
    Ok(mesher)
}

/// The most chunks a panorama reaches from where it stands.
const PANORAMA_RADIUS_MAX: u32 = 12;
/// The farthest `Viewer.facing_land` looks, in chunks: the view's farthest distance.
const FACING_RADIUS_MAX: u32 = 32;
/// How far around its point a panorama looks for higher ground, in blocks.
const NEARBY: i32 = 5;

/// The world around a point as the player would see it standing there: the
/// meshes of the columns within a radius, and the ground to stand on.
#[napi(object)]
#[allow(missing_debug_implementations)] // napi's Buffer has no Debug.
pub struct Panorama {
    /// The same batch format as `Viewer.mesh`.
    pub mesh: Buffer,
    /// The highest block at or below the asked height at the point, which
    /// has air above it; none where the point's column has no chunk.
    pub ground: Option<i32>,
    /// The highest ground (leaves left out) within a few blocks of the point:
    /// standing in a pit, a camera rises above it to see the land.
    pub nearby: Option<i32>,
    /// Columns that have blocks; 0 when the area has no chunks.
    pub columns: u32,
    /// Where the land does not lie all around the point, as at the edge of
    /// what the game has generated: the view's yaw facing the middle of the
    /// land. None where it lies all around.
    pub toward_land: Option<f64>,
}

#[derive(Debug, Default)]
pub struct PanoramaParts {
    mesh: Vec<u8>,
    ground: Option<i32>,
    nearby: Option<i32>,
    columns: u32,
    toward_land: Option<f64>,
}

#[derive(Debug)]
pub struct PanoramaTask {
    mesher: Arc<Mesher>,
    source: Arc<WorldSource>,
    at: (i32, i32, i32),
    radius: i32,
}

impl Task for PanoramaTask {
    type Output = PanoramaParts;
    type JsValue = Panorama;

    fn compute(&mut self) -> Result<Self::Output> {
        let (x, y, z) = self.at;
        let ground = ground_at(&self.source, x, y, z);
        let nearby = (-NEARBY..=NEARBY)
            .flat_map(|dz| (-NEARBY..=NEARBY).map(move |dx| (dx, dz)))
            .filter_map(|(dx, dz)| ground_at(&self.source, x + dx, y, z + dz))
            .max();
        let positions = disc(x, z, self.radius);
        // Each column's bytes, and whether it has faces: its bytes never are empty, as they start with a header.
        let meshes: Vec<(Vec<u8>, bool)> = parallel_map(&positions, |&(px, pz)| {
            let mesh = self.mesher.mesh_column(&self.source, px, pz);
            (mesh.to_bytes(), !mesh.is_empty())
        });
        let mut bytes = Vec::new();
        let mut columns = 0;
        let mut land = Vec::new();
        for ((px, pz), (mesh, has_faces)) in positions.iter().zip(meshes) {
            if has_faces {
                columns += 1;
                land.push((px * 16 + 8 - x, pz * 16 + 8 - z));
            }
            bytes.extend_from_slice(&px.to_le_bytes());
            bytes.extend_from_slice(&pz.to_le_bytes());
            bytes.extend_from_slice(&u32::try_from(mesh.len()).unwrap_or(0).to_le_bytes());
            bytes.extend_from_slice(&mesh);
        }
        Ok(PanoramaParts {
            mesh: bytes,
            ground,
            nearby,
            columns,
            toward_land: toward_land(&land, positions.len()),
        })
    }

    fn resolve(&mut self, _env: Env, p: Self::Output) -> Result<Self::JsValue> {
        Ok(Panorama {
            mesh: p.mesh.into(),
            ground: p.ground,
            nearby: p.nearby,
            columns: p.columns,
            toward_land: p.toward_land,
        })
    }
}

/// The chunks of a round area `r` chunks round the chunk of block `x`, `z`,
/// as the game loads one, nearest first.
fn disc(x: i32, z: i32, r: i32) -> Vec<(i32, i32)> {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let mut offsets: Vec<(i32, i32)> = (-r..=r)
        .flat_map(|dz| (-r..=r).map(move |dx| (dx, dz)))
        .filter(|&(dx, dz)| dx * dx + dz * dz <= r * r + r)
        .collect();
    offsets.sort_by_key(|&(dx, dz)| dx * dx + dz * dz);
    offsets.into_iter().map(|(dx, dz)| (cx + dx, cz + dz)).collect()
}

/// The yaw (0 faces north, -z, and grows towards the west) facing the middle
/// of the land: columns with blocks, at block offsets from a point, out of
/// `area` columns around it. None where land fills nine tenths of the area,
/// so a camera sees land whichever way it looks, or where its middle lies
/// within half a chunk of the point, which gives it no direction.
fn toward_land(land: &[(i32, i32)], area: usize) -> Option<f64> {
    if land.is_empty() || land.len() * 10 >= area * 9 {
        return None;
    }
    let n = land.len() as f64;
    let dx = land.iter().map(|&(x, _)| f64::from(x)).sum::<f64>() / n;
    let dz = land.iter().map(|&(_, z)| f64::from(z)).sum::<f64>() / n;
    (dx.hypot(dz) > 8.0).then(|| (-dx).atan2(-dz))
}

/// The height nearest to `y`, from `low` to `high`, where a camera at `x`,
/// `z` has nothing within three blocks of it: not inside a tree or rock.
/// The higher of two as near; `y` where there is none.
fn clear_height(source: &WorldSource, [x, y, z]: [i32; 3], low: i32, high: i32) -> i32 {
    const AROUND: i32 = 3;
    let empty = |h: i32| {
        (x - AROUND..=x + AROUND).all(|bx| {
            (z - AROUND..=z + AROUND).all(|bz| {
                let Some(chunk) = source.chunk(bx.div_euclid(16), bz.div_euclid(16)) else { return true };
                let local = |v: i32| v.rem_euclid(16).unsigned_abs() as usize;
                chunk.block(local(bx), h, local(bz)).is_none_or(cubit_mesh::is_air)
            })
        })
    };
    let mut known: HashMap<i32, bool> = HashMap::new();
    let mut clear = |h: i32| {
        (low..=high).contains(&h)
            && (h - AROUND..=h + AROUND).all(|l| *known.entry(l).or_insert_with(|| empty(l)))
    };
    (0..=(high - y).max(y - low).max(0))
        .find_map(|d| [y + d, y - d].into_iter().find(|&h| clear(h)))
        .unwrap_or(y)
}

/// The highest block at or below `y` in the column at `x`, `z` that has two
/// blocks of room above it: where a player stands. Leaves count as room, as
/// the game's own spawn rule leaves them out (its `MOTION_BLOCKING_NO_LEAVES`
/// height map), so a player stands under a tree, not on it.
fn ground_at(source: &WorldSource, x: i32, y: i32, z: i32) -> Option<i32> {
    let chunk = source.chunk(x.div_euclid(16), z.div_euclid(16))?;
    let (lx, lz) = (x.rem_euclid(16).unsigned_abs() as usize, z.rem_euclid(16).unsigned_abs() as usize);
    let top = chunk.top(lx, lz)?;
    let solid = |h: i32| {
        chunk.block(lx, h, lz).is_some_and(|b| !cubit_mesh::is_air(b) && !b.name.ends_with("_leaves"))
    };
    let start = y.min(top);
    let bottom = chunk.sections().first().map_or(start, |s| s.y * 16);
    (bottom..=start).rev().find(|&h| solid(h) && !solid(h + 1) && !solid(h + 2))
}

#[derive(Debug)]
pub struct FacesTask {
    jars: Vec<PathBuf>,
    uuids: Vec<String>,
}

impl Task for FacesTask {
    type Output = Vec<Vec<u8>>;
    type JsValue = Vec<Buffer>;

    fn compute(&mut self) -> Result<Self::Output> {
        let mesher = mesher_for(&self.jars)?;
        Ok(self
            .uuids
            .iter()
            .map(|u| {
                cubit_world::players::parse_uuid(u)
                    .and_then(|uuid| mesher.assets().default_face(uuid).ok().flatten())
                    .map_or_else(Vec::new, |image| image.rgba)
            })
            .collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into_iter().map(Buffer::from).collect())
    }
}

/// The front of the head of a skin image (a PNG of 64 x 64 or 64 x 32 as
/// Mojang serves it), with the hat over it: 8 x 8 RGBA; none for a file that
/// is not such a skin.
#[napi]
pub fn skin_face(png: Buffer) -> Option<Buffer> {
    let image = cubit_assets::decode_png(&png).ok()?;
    cubit_assets::skins::head_front(&image).map(|face| face.rgba.into())
}

/// The face the game shows for each player UUID when it has none of the
/// player's own skin, from the jars' default skins: 8 x 8 RGBA, or empty
/// where the jars have none. Shares the jars' loaded assets with viewers.
#[napi]
pub fn default_faces(jars: Vec<String>, uuids: Vec<String>) -> AsyncTask<FacesTask> {
    AsyncTask::new(FacesTask { jars: jars.into_iter().map(PathBuf::from).collect(), uuids })
}

#[derive(Debug)]
pub struct OpenTask {
    world: PathBuf,
    dimension: Dimension,
    jars: Vec<PathBuf>,
}

impl Task for OpenTask {
    type Output = Viewer;
    type JsValue = Viewer;

    fn compute(&mut self) -> Result<Self::Output> {
        if cubit_bedrock::is_bedrock_world(&self.world) {
            // Bedrock blocks are read as Java's, so the view, collisions and palette are Java's tables'.
            let world = cubit_bedrock::World::open(&self.world).map_err(error)?;
            let dimension = match self.dimension {
                Dimension::Overworld => cubit_bedrock::Dimension::OVERWORLD,
                Dimension::Nether => cubit_bedrock::Dimension::NETHER,
                Dimension::End => cubit_bedrock::Dimension::END,
            };
            let mesher = mesher_for(&self.jars)?;
            // Staged edits show as for a Java world: the stage keeps a Bedrock world's chunks as Java documents.
            let stage = cubit_world::stage::Stage::location_for(&self.world).map_err(error)?;
            let staged_dimension = self.dimension;
            let overlay: cubit_mesh::Overlay = Arc::new(move |cx, cz| {
                cubit_world::stage::staged_in(&stage, staged_dimension, cx, cz).ok().flatten().map(
                    |s| match s {
                        cubit_world::stage::Staged::Document(nbt) => cubit_mesh::Staged::Document(nbt),
                        cubit_world::stage::Staged::Gone => cubit_mesh::Staged::Gone,
                    },
                )
            });
            let source = WorldSource::bedrock_with_overlay(Arc::new(world), dimension, overlay);
            return Ok(Viewer {
                mesher,
                source: Arc::new(source),
                data_version: cubit_registry::bedrock::JAVA_DATA_VERSION,
                era: None,
            });
        }
        // The world's own data version decides where its dimensions are.
        let data_version = cubit_world::data_version(&self.world).map_err(error)?;
        // A server world before 26.1 keeps the Nether and the End in folders of their own.
        let layout = cubit_world::Layout::of(&self.world).map_err(error)?;
        let region_folder = layout.root().join(layout.region_folder(self.dimension));
        let mesher = mesher_for(&self.jars)?;
        // The view shows the world as staged: a staged chunk stands in for the
        // world's own (see cubit_world::stage).
        let stage = cubit_world::stage::Stage::location_for(&self.world).map_err(error)?;
        let dimension = self.dimension;
        let overlay: cubit_mesh::Overlay = Arc::new(move |cx, cz| {
            cubit_world::stage::staged_in(&stage, dimension, cx, cz).ok().flatten().map(|s| match s {
                cubit_world::stage::Staged::Document(nbt) => cubit_mesh::Staged::Document(nbt),
                cubit_world::stage::Staged::Gone => cubit_mesh::Staged::Gone,
            })
        });
        let source = WorldSource::with_overlay(&region_folder, overlay)
            .flattened(data_version < cubit_chunk::FLATTENING);
        // One of before 1.13 is read in 1.13.2's form.
        let era = cubit_world::old_world::era(&self.world).map_err(error)?;
        let data_version = if data_version < cubit_chunk::FLATTENING {
            cubit_datafix::legacy::FLATTENED
        } else {
            data_version
        };
        Ok(Viewer { mesher, source: Arc::new(source), data_version, era })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Opens a dimension of a world, `overworld`, `nether` or `end`, with client
/// jars, the first searched first. Loads every block texture, so this takes
/// a moment.
#[napi]
pub fn open_viewer(world: String, dimension: String, jars: Vec<String>) -> Result<AsyncTask<OpenTask>> {
    let dimension = match dimension.as_str() {
        "overworld" => Dimension::Overworld,
        "nether" => Dimension::Nether,
        "end" => Dimension::End,
        other => return Err(error(format!("{other:?} is not overworld, nether or end"))),
    };
    Ok(AsyncTask::new(OpenTask {
        world: PathBuf::from(world),
        dimension,
        jars: jars.into_iter().map(PathBuf::from).collect(),
    }))
}

#[derive(Debug)]
pub struct MeshTask {
    mesher: Arc<Mesher>,
    source: Arc<WorldSource>,
    columns: Vec<(i32, i32)>,
}

impl Task for MeshTask {
    type Output = Vec<u8>;
    type JsValue = Buffer;

    /// Meshes the columns on all cores. The result holds, for each column in
    /// order: x and z as i32, the byte length as u32, then the column's bytes.
    fn compute(&mut self) -> Result<Self::Output> {
        let threads = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .min(self.columns.len().max(1));
        let next = AtomicUsize::new(0);
        let mut results: Vec<Option<Vec<u8>>> = vec![None; self.columns.len()];
        let slots: Vec<std::sync::Mutex<Option<Vec<u8>>>> =
            (0..self.columns.len()).map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(x, z)) = self.columns.get(i) else { break };
                        let bytes = self.mesher.mesh_column(&self.source, x, z).to_bytes();
                        *slots[i].lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bytes);
                    }
                });
            }
        });
        for (slot, out) in slots.into_iter().zip(results.iter_mut()) {
            *out = slot.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        let mut out = Vec::new();
        for ((x, z), bytes) in self.columns.iter().zip(results) {
            let bytes = bytes.unwrap_or_default();
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(0).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

/// The block a ray hit.
#[napi(object)]
#[derive(Debug)]
pub struct PickHit {
    /// Block coordinates x, y, z.
    pub block: Vec<i32>,
    /// `down`, `up`, `north`, `south`, `west` or `east`.
    pub face: String,
    /// The block state, such as `minecraft:oak_stairs[facing=east,half=bottom]`.
    pub state: String,
    pub distance: f64,
    /// The outline: boxes relative to the block, six numbers each (min x y z, max x y z).
    pub boxes: Vec<f64>,
    /// The biome there, such as `minecraft:plains`; absent where the chunk keeps none.
    pub biome: Option<String>,
}

#[derive(Debug)]
pub struct PickTask {
    mesher: Arc<Mesher>,
    source: Arc<WorldSource>,
    origin: [f64; 3],
    direction: [f64; 3],
    max_distance: f64,
    options: PickOptions,
}

impl Task for PickTask {
    type Output = Option<PickHit>;
    type JsValue = Option<PickHit>;

    fn compute(&mut self) -> Result<Self::Output> {
        let hit =
            self.mesher.pick(&self.source, self.origin, self.direction, self.max_distance, self.options);
        let biome_at = |[x, y, z]: [i32; 3]| {
            let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
            self.source
                .chunk(x.div_euclid(16), z.div_euclid(16))
                .and_then(|c| c.biome(local(x), y, local(z)).map(str::to_owned))
        };
        Ok(hit.map(|h| PickHit {
            biome: biome_at(h.block),
            block: h.block.to_vec(),
            face: format!("{:?}", h.face).to_lowercase(),
            state: h.state.to_string(),
            distance: h.distance,
            boxes: h.boxes.iter().flat_map(|b| b.iter().flatten().map(|&v| f64::from(v))).collect(),
        }))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// A move of the viewpoint; see `cubit_world::moves`.
#[derive(Debug, Clone, Copy)]
enum Move {
    /// Up a floor from feet at this height in the column.
    Up {
        x: i32,
        z: i32,
        feet: f64,
    },
    Down {
        x: i32,
        z: i32,
        feet: f64,
    },
    /// Onto the block at x, y, z.
    Onto {
        at: [i32; 3],
    },
    /// Through the wall in front of the eyes.
    Through {
        eye: [f64; 3],
        direction: [f64; 3],
        eye_height: f64,
    },
}

#[derive(Debug)]
pub struct MoveTask {
    source: Arc<WorldSource>,
    data_version: i32,
    step: Move,
}

/// How far through a wall a move looks.
const THROUGH_DISTANCE: f64 = 64.0;

impl MoveTask {
    /// The collision of the block at x, y, z as the view has it, staged edits included.
    fn collision(&self, [x, y, z]: [i32; 3]) -> cubit_registry::Collision {
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        self.source
            .chunk(x.div_euclid(16), z.div_euclid(16))
            .and_then(|c| {
                c.block(local(x), y, local(z)).map(|s| cubit_registry::collision(s, self.data_version))
            })
            .unwrap_or(cubit_registry::Collision::None)
    }

    /// The lowest and highest block height of the column's chunk.
    fn heights(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let chunk = self.source.chunk(x.div_euclid(16), z.div_euclid(16))?;
        let sections = chunk.sections();
        Some((sections.first()?.y * 16, sections.last()?.y * 16 + 15))
    }
}

impl Task for MoveTask {
    /// The feet x, y, z to move to; absent when there is nowhere.
    type Output = Option<Vec<f64>>;
    type JsValue = Option<Vec<f64>>;

    fn compute(&mut self) -> Result<Self::Output> {
        use cubit_world::moves;
        Ok(match self.step {
            Move::Up { x, z, feet } => self.heights(x, z).and_then(|(_, max)| {
                moves::floor_above(feet, max, |y| self.collision([x, y, z]))
                    .map(|y| vec![f64::from(x) + 0.5, y, f64::from(z) + 0.5])
            }),
            Move::Down { x, z, feet } => self.heights(x, z).and_then(|(min, _)| {
                moves::floor_below(feet, min, |y| self.collision([x, y, z]))
                    .map(|y| vec![f64::from(x) + 0.5, y, f64::from(z) + 0.5])
            }),
            Move::Onto { at: [x, y, z] } => self.heights(x, z).and_then(|(_, max)| {
                moves::stand_above(y, max, |b| self.collision([x, b, z]))
                    .map(|y| vec![f64::from(x) + 0.5, y, f64::from(z) + 0.5])
            }),
            Move::Through { eye, direction, eye_height } => {
                moves::through(eye, direction, eye_height, THROUGH_DISTANCE, |b| self.collision(b))
                    .map(|[x, y, z]| vec![x, y - eye_height, z])
            }
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// What is known about a place: its chunk's facts, the column's highest
/// block and the biome there.
#[napi(object)]
#[derive(Debug)]
pub struct PlaceInfo {
    /// Absent where the game has not generated the chunk, or it cannot be read.
    pub chunk: Option<ChunkInfo>,
    /// The height of the column's highest block that is not air.
    pub top: Option<i32>,
    /// Such as `minecraft:plains`; absent before 1.18, whose chunks name biomes by number.
    pub biome: Option<String>,
}

/// What a chunk's file says about it; see `cubit_mesh::ChunkFacts`.
#[napi(object)]
#[derive(Debug)]
pub struct ChunkInfo {
    pub data_version: i32,
    pub status: Option<String>,
    pub inhabited_ticks: Option<f64>,
    pub last_update: Option<f64>,
    /// Milliseconds since the Unix epoch.
    pub written: Option<f64>,
    pub stored_bytes: Option<f64>,
    pub compression: Option<String>,
    pub external: bool,
    pub staged: bool,
    pub sections: u32,
    pub block_entities: u32,
}

#[derive(Debug)]
pub struct PlaceTask {
    source: Arc<WorldSource>,
    at: [i32; 3],
}

impl Task for PlaceTask {
    type Output = PlaceInfo;
    type JsValue = PlaceInfo;

    fn compute(&mut self) -> Result<Self::Output> {
        let [x, y, z] = self.at;
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        #[allow(clippy::cast_precision_loss)]
        let chunk = self.source.facts(cx, cz).map(|f| ChunkInfo {
            data_version: f.data_version,
            status: f.status,
            inhabited_ticks: f.inhabited_ticks.map(|v| v as f64),
            last_update: f.last_update.map(|v| v as f64),
            written: f.written.map(|s| f64::from(s) * 1000.0),
            stored_bytes: f.stored_bytes.map(|v| v as f64),
            compression: f.compression,
            external: f.external,
            staged: f.staged,
            sections: u32::try_from(f.sections).unwrap_or(u32::MAX),
            block_entities: u32::try_from(f.block_entities).unwrap_or(u32::MAX),
        });
        let view = self.source.chunk(cx, cz);
        let top = view.as_ref().and_then(|c| c.top(local(x), local(z)));
        let biome = view.as_ref().and_then(|c| c.biome(local(x), y, local(z)).map(str::to_owned));
        Ok(PlaceInfo { chunk, top, biome })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// The biomes of an area seen from above, a cell of `step` blocks each,
/// the biome at each cell's centre column just above its highest block.
#[napi(object)]
#[derive(Debug)]
pub struct BiomeMap {
    /// The biomes the cells name, such as `minecraft:plains`.
    pub palette: Vec<String>,
    /// Row by row from the north-west, west to east: an index into
    /// `palette`, or 65,535 where no chunk is generated.
    pub cells: Vec<u32>,
}

#[derive(Debug)]
pub struct BiomeMapTask {
    source: Arc<WorldSource>,
    from: [i32; 2],
    size: [u32; 2],
    step: i32,
}

impl Task for BiomeMapTask {
    type Output = BiomeMap;
    type JsValue = BiomeMap;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut palette: Vec<String> = Vec::new();
        let mut cells = Vec::with_capacity((self.size[0] * self.size[1]) as usize);
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let half = self.step / 2;
        for row in 0..self.size[1] {
            for col in 0..self.size[0] {
                let x = self.from[0] + i32::try_from(col).unwrap_or(0) * self.step + half;
                let z = self.from[1] + i32::try_from(row).unwrap_or(0) * self.step + half;
                let biome = self.source.chunk(x.div_euclid(16), z.div_euclid(16)).and_then(|c| {
                    let top = c.top(local(x), local(z)).unwrap_or(0);
                    c.biome(local(x), top + 1, local(z))
                        .or_else(|| c.biome(local(x), top, local(z)))
                        .map(str::to_owned)
                });
                cells.push(match biome {
                    Some(b) => match palette.iter().position(|p| *p == b) {
                        Some(i) => u32::try_from(i).unwrap_or(u32::MAX),
                        None => {
                            palette.push(b);
                            u32::try_from(palette.len() - 1).unwrap_or(u32::MAX)
                        }
                    },
                    None => 65_535,
                });
            }
        }
        Ok(BiomeMap { palette, cells })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[napi]
impl Viewer {
    /// What the game's `place` command can put into the world: the
    /// version's features, structures and structure templates, by id.
    #[napi]
    pub fn worldgen(&self) -> WorldgenList {
        let ids = self.mesher.assets().worldgen_ids();
        WorldgenList { features: ids.features, structures: ids.structures, templates: ids.templates }
    }

    /// The biomes of the world's game version, by name; for a Bedrock
    /// world, those of the Java version it is read as that Bedrock has, as
    /// only those can be written to it.
    #[napi]
    pub fn biomes(&self) -> Vec<String> {
        cubit_registry::biomes(self.data_version)
            .names()
            .iter()
            .filter(|n| !self.source.is_bedrock() || cubit_registry::bedrock::bedrock_biome(n).is_some())
            .filter(|n| {
                let number = || cubit_registry::biomes(self.data_version).id_of(n);
                self.era.is_none_or(|era| number().is_some_and(|b| era.has_biome(b)))
            })
            .map(|n| (*n).to_owned())
            .collect()
    }

    /// The biomes of `width` x `height` cells of `step` blocks, the first
    /// cell's north-west corner at block x, z. At most 512 x 512 cells.
    #[napi]
    pub fn biome_map(
        &self,
        x: i32,
        z: i32,
        width: u32,
        height: u32,
        step: i32,
    ) -> Result<AsyncTask<BiomeMapTask>> {
        if width == 0 || height == 0 || width > 512 || height > 512 || !(1..=64).contains(&step) {
            return Err(error("a biome map is 1 to 512 cells a side, each 1 to 64 blocks"));
        }
        Ok(AsyncTask::new(BiomeMapTask {
            source: self.source.clone(),
            from: [x, z],
            size: [width, height],
            step,
        }))
    }

    /// Feet x, y, z one floor up from feet at x, y, z: through the
    /// ceiling, onto the floor above. Absent when there is none.
    #[napi]
    pub fn floor_above(&self, x: f64, y: f64, z: f64) -> AsyncTask<MoveTask> {
        self.move_task(Move::Up { x: cubit_world::moves::block(x), z: cubit_world::moves::block(z), feet: y })
    }

    /// Feet x, y, z one floor down from feet at x, y, z: below the floor
    /// under them, onto the next one. Absent when there is none.
    #[napi]
    pub fn floor_below(&self, x: f64, y: f64, z: f64) -> AsyncTask<MoveTask> {
        self.move_task(Move::Down {
            x: cubit_world::moves::block(x),
            z: cubit_world::moves::block(z),
            feet: y,
        })
    }

    /// Feet x, y, z standing on the block at x, y, z, or on the first place
    /// to stand above it. Absent when there is none.
    #[napi]
    pub fn stand_above(&self, x: i32, y: i32, z: i32) -> AsyncTask<MoveTask> {
        self.move_task(Move::Onto { at: [x, y, z] })
    }

    /// Feet x, y, z beyond the wall in front of eyes at `eye` looking along
    /// `direction`, within 64 blocks. Absent when nothing is in the way or
    /// there is no room beyond it.
    #[napi]
    pub fn through(
        &self,
        eye: Vec<f64>,
        direction: Vec<f64>,
        eye_height: f64,
    ) -> Result<AsyncTask<MoveTask>> {
        let three = |v: &[f64]| match v {
            [x, y, z] if v.iter().all(|c| c.is_finite()) => Ok([*x, *y, *z]),
            _ => Err(error("eye and direction are three finite numbers each")),
        };
        if !(0.0..=4.0).contains(&eye_height) {
            return Err(error("the eye height is 0 to 4 blocks"));
        }
        Ok(self.move_task(Move::Through { eye: three(&eye)?, direction: three(&direction)?, eye_height }))
    }

    fn move_task(&self, step: Move) -> AsyncTask<MoveTask> {
        AsyncTask::new(MoveTask { source: self.source.clone(), data_version: self.data_version, step })
    }

    /// What is known about the place at block x, y, z: its chunk, its
    /// column's highest block and its biome.
    #[napi]
    pub fn place_info(&self, x: i32, y: i32, z: i32) -> AsyncTask<PlaceTask> {
        AsyncTask::new(PlaceTask { source: self.source.clone(), at: [x, y, z] })
    }

    /// The first block the ray hits within `max_distance` blocks. Water and
    /// lava stop it only when `fluids` is true.
    #[napi]
    pub fn pick(
        &self,
        origin: Vec<f64>,
        direction: Vec<f64>,
        max_distance: f64,
        fluids: bool,
    ) -> Result<AsyncTask<PickTask>> {
        let three = |v: &[f64], what: &str| -> Result<[f64; 3]> {
            match v {
                [x, y, z] if v.iter().all(|c| c.is_finite()) => Ok([*x, *y, *z]),
                _ => Err(error(format!("{what} must be three finite numbers"))),
            }
        };
        Ok(AsyncTask::new(PickTask {
            mesher: self.mesher.clone(),
            source: self.source.clone(),
            origin: three(&origin, "origin")?,
            direction: three(&direction, "direction")?,
            max_distance: max_distance.clamp(0.0, 4096.0),
            options: PickOptions { fluids },
        }))
    }

    /// The texture array with its mipmaps. Fixed once the viewer is open.
    #[napi]
    pub fn textures(&self) -> ViewerTextures {
        let array = self.mesher.assets().texture_array();
        ViewerTextures {
            size: array.size,
            layers: u32::try_from(array.layers.len()).unwrap_or(0),
            levels: array.mip_levels().into_iter().map(Buffer::from).collect(),
        }
    }

    /// Every block of the world's version with its icon and tags, and the
    /// creative inventory's tabs; see `Mesher::palette`.
    #[napi]
    pub fn palette(&self) -> AsyncTask<PaletteTask> {
        AsyncTask::new(PaletteTask(self.mesher.clone(), self.data_version, self.era))
    }

    /// Forgets chunks, given as x, z pairs, so they are read again: after an
    /// edit changed them.
    #[napi]
    pub fn forget(&self, chunks: Vec<i32>) {
        let chunks: Vec<(i32, i32)> = chunks.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect();
        self.source.forget(&chunks);
    }

    /// Forgets everything read, after the world's own files changed.
    #[napi]
    pub fn forget_all(&self) {
        self.source.forget_all();
    }

    /// Meshes columns given as x, z pairs.
    #[napi]
    pub fn mesh(&self, columns: Vec<i32>) -> AsyncTask<MeshTask> {
        let columns = columns.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect();
        AsyncTask::new(MeshTask { mesher: self.mesher.clone(), source: self.source.clone(), columns })
    }

    /// The clipboard as it would be pasted, turned clockwise by `quarters`
    /// after `mirror` (`none`, `north_south` or `east_west`), meshed in a
    /// frame of its own for a see-through preview; null without a clipboard
    /// or for one of more than about 4 million blocks.
    #[napi]
    pub fn paste_preview(&self, quarters: i32, mirror: String) -> Result<AsyncTask<PreviewTask>> {
        let mirror = match mirror.as_str() {
            "none" => Mirror::None,
            "north_south" => Mirror::NorthSouth,
            "east_west" => Mirror::EastWest,
            other => return Err(error(format!("{other:?} is not none, north_south or east_west"))),
        };
        Ok(AsyncTask::new(PreviewTask {
            mesher: self.mesher.clone(),
            data_version: self.data_version,
            bedrock: self.source.is_bedrock(),
            transform: Transform::new(Rotation::from_quarters(quarters), mirror),
        }))
    }

    /// A structure file (`.schem`, `.nbt`, `.litematic` or `.mcstructure`) meshed in this
    /// world's version for a picture of it, without touching the clipboard.
    #[napi]
    pub fn structure_preview(&self, path: String) -> AsyncTask<StructurePreviewTask> {
        AsyncTask::new(StructurePreviewTask {
            mesher: self.mesher.clone(),
            data_version: self.data_version,
            bedrock: self.source.is_bedrock(),
            path: PathBuf::from(path),
        })
    }

    /// The world around block `x`, `y`, `z` as the player would see it
    /// standing there: the columns within `radius` chunks (at most 12), and
    /// the ground below the point to stand on.
    #[napi]
    pub fn panorama(&self, x: i32, y: i32, z: i32, radius: u32) -> AsyncTask<PanoramaTask> {
        AsyncTask::new(PanoramaTask {
            mesher: self.mesher.clone(),
            source: self.source.clone(),
            at: (x, y, z),
            radius: i32::try_from(radius.min(PANORAMA_RADIUS_MAX)).unwrap_or(0),
        })
    }

    /// Where the chunks the world has within `radius` chunks (at most 32) of
    /// block `x`, `z` do not lie all around it, as at the edge of what the
    /// game has generated: the view's yaw facing their middle. None where
    /// they lie all around. Read from which chunks exist, not their blocks,
    /// so a view can start facing the land before any of it is drawn.
    #[napi]
    pub fn facing_land(&self, x: i32, z: i32, radius: u32) -> Option<f64> {
        let area = disc(x, z, i32::try_from(radius.min(FACING_RADIUS_MAX)).unwrap_or(0));
        let present: std::collections::HashSet<(i32, i32)> =
            self.source.chunk_positions().into_iter().collect();
        let land: Vec<(i32, i32)> = area
            .iter()
            .filter(|p| present.contains(p))
            .map(|&(px, pz)| (px * 16 + 8 - x, pz * 16 + 8 - z))
            .collect();
        toward_land(&land, area.len())
    }

    /// The height nearest to block y, from `low` to `high`, where a camera at
    /// x, z is inside nothing; y where there is none.
    #[napi]
    pub fn clear_height(&self, x: i32, y: i32, z: i32, low: i32, high: i32) -> i32 {
        clear_height(&self.source, [x, y, z], low, high)
    }

    /// Every chunk that exists, as x, z pairs, from the region headers.
    #[napi]
    pub fn chunk_positions(&self) -> Vec<i32> {
        self.source.chunk_positions().into_iter().flat_map(|(x, z)| [x, z]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::toward_land;

    /// The columns of a disc 8 chunks round, as block offsets from the middle
    /// of its middle chunk, kept where `keep` says; and how many it has.
    fn disc(keep: impl Fn(i32, i32) -> bool) -> (Vec<(i32, i32)>, usize) {
        let all: Vec<(i32, i32)> = (-8..=8)
            .flat_map(|dz| (-8..=8).map(move |dx| (dx, dz)))
            .filter(|&(dx, dz)| dx * dx + dz * dz <= 72)
            .collect();
        let n = all.len();
        (all.into_iter().filter(|&(dx, dz)| keep(dx, dz)).map(|(dx, dz)| (dx * 16, dz * 16)).collect(), n)
    }

    fn yaw(keep: impl Fn(i32, i32) -> bool) -> Option<f64> {
        let (land, area) = disc(keep);
        toward_land(&land, area)
    }

    #[test]
    fn faces_the_land_only_where_it_does_not_lie_all_around() {
        assert_eq!(yaw(|_, _| true), None, "land all around");
        assert_eq!(yaw(|dx, dz| (dx, dz) != (8, 0)), None, "land all around but a chunk");
        assert_eq!(yaw(|_, _| false), None, "no land");
        assert_eq!(yaw(|dx, dz| dx.abs() <= 2 && dz.abs() <= 2), None, "a little land, around the point");
        let close = |yaw: Option<f64>, want: f64| yaw.is_some_and(|y| (y - want).abs() < 0.2);
        assert!(close(yaw(|_, dz| dz < 0), 0.0), "north is yaw 0");
        assert!(close(yaw(|dx, _| dx < 0), std::f64::consts::FRAC_PI_2), "west is a quarter turn");
        assert!(close(yaw(|dx, _| dx > 0), -std::f64::consts::FRAC_PI_2), "east is minus a quarter turn");
        // The game's own small world: 28 chunks, its spawn chunk at their east edge.
        let game = [
            (-4, -1),
            (-3, -4),
            (-3, -3),
            (-3, -2),
            (-3, -1),
            (-3, 0),
            (-3, 2),
            (-3, 4),
            (-2, -4),
            (-2, -1),
            (-2, 0),
            (-2, 1),
            (-2, 3),
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (-1, 2),
            (-1, 3),
            (-1, 4),
            (0, -2),
            (0, 0),
            (0, 1),
            (0, 2),
            (0, 3),
            (1, 1),
            (1, 2),
            (1, 3),
            (2, 1),
        ];
        let (_, area) = disc(|_, _| true);
        let land: Vec<(i32, i32)> = game.iter().map(|&(x, z)| (x * 16, z * 16)).collect();
        assert!(close(toward_land(&land, area), 2.0), "faces west by south: {:?}", toward_land(&land, area));
    }
}
