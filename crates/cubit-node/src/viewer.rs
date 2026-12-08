//! The 3D viewer's link to the Rust core: assets, meshing and chunk reading.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cubit_assets::{Archive, Assets};
use cubit_mesh::{IconLayer, Mesher, PaletteIcon, PickOptions, WorldSource};
use cubit_world::Dimension;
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
/// `south` and `east`, `flat` from `flat`, or `none`.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PaletteEntry {
    pub id: String,
    /// The state the icon shows, such as `minecraft:oak_log[axis=y]`.
    pub state: String,
    pub kind: String,
    pub top: Vec<PaletteLayer>,
    pub south: Vec<PaletteLayer>,
    pub east: Vec<PaletteLayer>,
    pub flat: Vec<PaletteLayer>,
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

/// The palette: every block of the world's version, and the creative
/// inventory's tabs that hold any of them.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct Palette {
    pub blocks: Vec<PaletteEntry>,
    pub tabs: Vec<PaletteTab>,
}

fn layers(l: &[IconLayer]) -> Vec<PaletteLayer> {
    l.iter().map(|l| PaletteLayer { texture: l.texture, tint: l.tint }).collect()
}

#[derive(Debug)]
pub struct PaletteTask(Arc<Mesher>, i32);

impl Task for PaletteTask {
    type Output = Palette;
    type JsValue = Palette;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut tags = self.0.assets().block_tags().map_err(error)?;
        let blocks: Vec<PaletteEntry> = self
            .0
            .palette()
            .into_iter()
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
                };
                match &b.icon {
                    PaletteIcon::Cube { top, south, east } => {
                        entry.kind = "cube".into();
                        entry.top = layers(top);
                        entry.south = layers(south);
                        entry.east = layers(east);
                    }
                    PaletteIcon::Flat(l) => {
                        entry.kind = "flat".into();
                        entry.flat = layers(l);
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
        // The world's own data version decides where its dimensions are.
        let data_version = cubit_world::data_version(&self.world)
            .map_err(error)?
            .ok_or_else(|| error("level.dat has no data version; Cubit reads worlds from 1.13 on"))?;
        let region_folder = self.world.join(self.dimension.region_folder(data_version));
        let archives = self
            .jars
            .iter()
            .map(|j| Archive::open(j))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(error)?;
        let mesher = Mesher::new(Arc::new(Assets::with_archives(archives))).map_err(error)?;
        // The view shows the world as staged: a staged chunk stands in for the
        // world's own (see cubit_world::stage).
        let stage = cubit_world::stage::Stage::location_for(&self.world).map_err(error)?;
        let dimension = self.dimension;
        let overlay: cubit_mesh::Overlay = Arc::new(move |cx, cz| {
            cubit_world::stage::staged_chunk_in(&stage, dimension, cx, cz).ok().flatten()
        });
        let source = WorldSource::with_overlay(&region_folder, overlay);
        Ok(Viewer { mesher: Arc::new(mesher), source: Arc::new(source), data_version })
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
        Ok(hit.map(|h| PickHit {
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

#[napi]
impl Viewer {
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
        AsyncTask::new(PaletteTask(self.mesher.clone(), self.data_version))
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

    /// Every chunk that exists, as x, z pairs, from the region headers.
    #[napi]
    pub fn chunk_positions(&self) -> Vec<i32> {
        self.source.chunk_positions().into_iter().flat_map(|(x, z)| [x, z]).collect()
    }
}
