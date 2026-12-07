//! The 3D viewer's link to the Rust core: assets, meshing and chunk reading.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cubit_assets::{Archive, Assets};
use cubit_mesh::{Mesher, WorldSource};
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

#[derive(Debug)]
pub struct OpenTask {
    region_folder: PathBuf,
    jars: Vec<PathBuf>,
}

impl Task for OpenTask {
    type Output = Viewer;
    type JsValue = Viewer;

    fn compute(&mut self) -> Result<Self::Output> {
        let archives = self
            .jars
            .iter()
            .map(|j| Archive::open(j))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(error)?;
        let mesher = Mesher::new(Arc::new(Assets::with_archives(archives))).map_err(error)?;
        Ok(Viewer { mesher: Arc::new(mesher), source: Arc::new(WorldSource::new(&self.region_folder)) })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Opens a block region folder with client jars, the first searched first.
/// Loads every block texture, so this takes a moment.
#[napi]
pub fn open_viewer(region_folder: String, jars: Vec<String>) -> AsyncTask<OpenTask> {
    AsyncTask::new(OpenTask {
        region_folder: PathBuf::from(region_folder),
        jars: jars.into_iter().map(PathBuf::from).collect(),
    })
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

#[napi]
impl Viewer {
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
