//! Turns chunk columns into compact meshes for Cubit's viewport.
//!
//! A column's mesh holds two kinds of records, each in an opaque list (solid
//! and cutout blocks, drawn with alpha testing) and a translucent list:
//!
//! **Faces**, 8 bytes, for whole block faces, which make up most terrain.
//! The shader builds the four corners from the block position and direction.
//!
//! ```text
//! word 0  bits 0-3   x within the chunk
//!         bits 4-7   z within the chunk
//!         bits 8-16  y above the column's base
//!         bits 17-19 direction: down, up, north, south, west, east
//!         bits 20-27 ambient occlusion of the four corners, 2 bits each,
//!                    3 = open, 0 = fully enclosed
//!         bits 28-30 texture orientation: rotation (bits 28-29), mirrored (bit 30)
//!         bit  31    split the quad along the other diagonal
//! word 1  bits 0-11  texture layer
//!         bits 12-27 tint colour, RGB 5:6:5
//!         bit  28    tinted
//!         bit  29    shaded by direction
//! ```
//!
//! **Quads**, 56 bytes, for any other model face: four corners, each with a
//! position relative to the column (x, z and height above the base, offset by
//! 8 blocks, in 1/128 block) and texture coordinates (offset by 2, in 1/8192).
//!
//! ```text
//! words 3i, 3i+1, 3i+2   corner i: x | z << 16, y | u << 16, v
//! word 12                texture layer | tint << 12 | tinted << 28
//! word 13                brightness (0-255) | emitted light << 8
//! ```
//!
//! A serialised column starts with a header of seven 32-bit words: the magic
//! `CUBM`, the format version, the base height and the four record counts.

// Bit packing: every narrowed value is bounded by the column grid (0 to 17),
// heights below 512, the 4096 texture layers, or is clamped first.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

mod pick;
mod source;
mod view;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use cubit_assets::{Assets, BakedBlock, BakedQuad, BiomeColors, BlockKind, DEFAULT_BIOME, Dir, Layer};
use cubit_chunk::BlockState;

pub use pick::{Hit, PickOptions};
pub use source::{CacheStats, ChunkFacts, Overlay, Staged, WorldSource};
pub use view::{ViewBlocks, ViewChunk, ViewSection, is_air};

const MAGIC: u32 = u32::from_le_bytes(*b"CUBM");
pub const FORMAT_VERSION: u32 = 1;

/// Words per quad record.
pub const QUAD_WORDS: usize = 14;

/// How the game colours a block's tinted faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tint {
    None,
    Grass,
    Foliage,
    DryFoliage,
    Water,
    Fixed(u32),
    Redstone(u8),
    Stem(u8),
}

fn tint_of(state: &BlockState) -> Tint {
    let name = state.name.strip_prefix("minecraft:").unwrap_or(&state.name);
    let int = |k: &str| state.property(k).and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
    match name {
        "grass_block" | "short_grass" | "grass" | "tall_grass" | "fern" | "large_fern" | "potted_fern"
        | "sugar_cane" | "bush" | "pink_petals" | "wildflowers" => Tint::Grass,
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" | "vine" => {
            Tint::Foliage
        }
        "leaf_litter" => Tint::DryFoliage,
        "birch_leaves" => Tint::Fixed(0x80A755),
        "spruce_leaves" => Tint::Fixed(0x619961),
        "lily_pad" => Tint::Fixed(0x208030),
        "attached_pumpkin_stem" | "attached_melon_stem" => Tint::Fixed(0xE0C71C),
        "water" | "bubble_column" | "water_cauldron" => Tint::Water,
        "redstone_wire" => Tint::Redstone(int("power")),
        "pumpkin_stem" | "melon_stem" => Tint::Stem(int("age")),
        _ => Tint::None,
    }
}

fn tint_color(tint: Tint, biome: &BiomeColors) -> Option<u32> {
    let clamp = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
    Some(match tint {
        Tint::None => return None,
        Tint::Grass => biome.grass,
        Tint::Foliage => biome.foliage,
        Tint::DryFoliage => biome.dry_foliage,
        Tint::Water => biome.water,
        Tint::Fixed(c) => c,
        Tint::Redstone(power) => {
            // The game's redstone wire colours.
            let f = f32::from(power) / 15.0;
            let r = f * 0.6 + if power > 0 { 0.4 } else { 0.3 };
            let g = (f * f * 0.7 - 0.5).max(0.0);
            let b = (f * f * 0.6 - 0.7).max(0.0);
            clamp(r) << 16 | clamp(g) << 8 | clamp(b)
        }
        Tint::Stem(age) => {
            let a = u32::from(age.min(7));
            (a * 32) << 16 | (255 - a * 8) << 8 | (a * 4)
        }
    })
}

fn rgb565(c: u32) -> u32 {
    let (r, g, b) = ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF);
    ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fluid {
    Water,
    Lava,
}

/// What meshing needs to know about one block state.
#[derive(Debug)]
struct BlockInfo {
    baked: Arc<BakedBlock>,
    /// Covers all six sides with opaque faces: a full opaque cube.
    solid_cube: bool,
    fluid: Option<Fluid>,
    tint: Tint,
}

/// A texture of an icon, with the colour that tints it, as RGB, where the
/// game tints it. A face can have several, drawn in order: grass's side is
/// dirt with a tinted overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconLayer {
    pub texture: u32,
    pub tint: Option<u32>,
}

/// How a palette shows a block, as the game's inventory does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteIcon {
    /// A full cube, drawn from above with its top, south and east faces.
    Cube { top: Vec<IconLayer>, south: Vec<IconLayer>, east: Vec<IconLayer> },
    /// Any other block, by one face or its particle texture.
    Flat(Vec<IconLayer>),
    /// One the game draws with a shape of its own code, such as a chest or
    /// a shield: its picture ([`cubit_assets::Assets::special_picture`]).
    Picture(cubit_assets::Image),
    /// Nothing to show, such as light.
    None,
}

/// A block of a palette: see [`Mesher::palette`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteBlock {
    /// Such as `minecraft:oak_log`.
    pub id: String,
    /// The state the icon shows, with every property its first variant has.
    pub state: BlockState,
    pub icon: PaletteIcon,
}

/// One column's mesh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnMesh {
    /// The lowest block height the records count from.
    pub base_y: i32,
    pub opaque_faces: Vec<[u32; 2]>,
    pub opaque_quads: Vec<[u32; QUAD_WORDS]>,
    pub translucent_faces: Vec<[u32; 2]>,
    pub translucent_quads: Vec<[u32; QUAD_WORDS]>,
}

impl ColumnMesh {
    pub fn is_empty(&self) -> bool {
        self.opaque_faces.is_empty()
            && self.opaque_quads.is_empty()
            && self.translucent_faces.is_empty()
            && self.translucent_quads.is_empty()
    }

    /// The column as bytes: the header, then the four lists in order, all
    /// little-endian 32-bit words.
    pub fn to_bytes(&self) -> Vec<u8> {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let mut words = vec![
            MAGIC,
            FORMAT_VERSION,
            self.base_y.cast_unsigned(),
            count(self.opaque_faces.len()),
            count(self.opaque_quads.len()),
            count(self.translucent_faces.len()),
            count(self.translucent_quads.len()),
        ];
        words.extend(self.opaque_faces.iter().flatten());
        words.extend(self.opaque_quads.iter().flatten());
        words.extend(self.translucent_faces.iter().flatten());
        words.extend(self.translucent_quads.iter().flatten());
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
}

/// Meshes columns with one set of assets. Safe to share between threads:
/// block states are resolved once and shared.
pub struct Mesher {
    assets: Arc<Assets>,
    blocks: Mutex<HashMap<BlockState, Arc<BlockInfo>>>,
    biomes: Mutex<HashMap<String, BiomeColors>>,
    water_texture: u32,
    lava_texture: u32,
}

impl std::fmt::Debug for Mesher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mesher").finish_non_exhaustive()
    }
}

const AIR: usize = 0;

fn dir_offset(d: Dir) -> [i32; 3] {
    match d {
        Dir::Down => [0, -1, 0],
        Dir::Up => [0, 1, 0],
        Dir::North => [0, 0, -1],
        Dir::South => [0, 0, 1],
        Dir::West => [-1, 0, 0],
        Dir::East => [1, 0, 0],
    }
}

fn opposite(d: Dir) -> Dir {
    match d {
        Dir::Down => Dir::Up,
        Dir::Up => Dir::Down,
        Dir::North => Dir::South,
        Dir::South => Dir::North,
        Dir::West => Dir::East,
        Dir::East => Dir::West,
    }
}

/// The corners of a unit face in the game's vertex order, as in the shader.
fn unit_corners(d: Dir) -> [[f32; 3]; 4] {
    match d {
        Dir::Down => [[0., 0., 1.], [0., 0., 0.], [1., 0., 0.], [1., 0., 1.]],
        Dir::Up => [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
        Dir::North => [[1., 1., 0.], [1., 0., 0.], [0., 0., 0.], [0., 1., 0.]],
        Dir::South => [[0., 1., 1.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.]],
        Dir::West => [[0., 1., 0.], [0., 0., 0.], [0., 0., 1.], [0., 1., 1.]],
        Dir::East => [[1., 1., 1.], [1., 0., 1.], [1., 0., 0.], [1., 1., 0.]],
    }
}

const BASE_UV: [[f32; 2]; 4] = [[0., 0.], [0., 1.], [1., 1.], [1., 0.]];

/// The orientation code when a quad's corners carry the whole texture in one
/// of its eight orientations.
fn uv_orientation(uvs: &[[f32; 2]; 4]) -> Option<u32> {
    for mirror in [false, true] {
        for rotation in 0..4 {
            let matches = (0..4).all(|i| {
                let [u, v] = BASE_UV[(i + rotation) % 4];
                let u = if mirror { 1.0 - u } else { u };
                (uvs[i][0] - u).abs() < 1e-4 && (uvs[i][1] - v).abs() < 1e-4
            });
            if matches {
                return Some(rotation as u32 | u32::from(mirror) << 2);
            }
        }
    }
    None
}

/// When the quad is exactly the block's full face on side `d`, its texture
/// coordinates in the canonical corner order. A model rotated by its block
/// state keeps its winding but starts at another corner, so any cyclic shift
/// of the canonical order counts.
fn full_face_uvs(q: &BakedQuad, d: Dir) -> Option<[[f32; 2]; 4]> {
    let corners = unit_corners(d);
    let same = |p: &[f32; 3], c: &[f32; 3]| (0..3).all(|k| (p[k] - c[k]).abs() < 1e-4);
    let shift = (0..4).find(|&k| (0..4).all(|i| same(&q.positions[i], &corners[(i + k) % 4])))?;
    // positions[i] sits at canonical corner (i + shift); move its uv there.
    let mut uvs = [[0.0; 2]; 4];
    for i in 0..4 {
        uvs[(i + shift) % 4] = q.uvs[i];
    }
    Some(uvs)
}

/// A column's blocks with a one-block border from its neighbours.
struct Grid {
    ids: Vec<u16>,
    height: usize,
}

impl Grid {
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let (x, y, z) = (x + 1, y + 1, z + 1);
        if !(0..18).contains(&x) || !(0..18).contains(&z) || y < 0 || y as usize >= self.height + 2 {
            return None;
        }
        Some((y as usize * 18 + z as usize) * 18 + x as usize)
    }

    fn get(&self, x: i32, y: i32, z: i32) -> usize {
        self.index(x, y, z).map_or(AIR, |i| usize::from(self.ids[i]))
    }
}

/// A small, fast position hash for choosing among weighted alternatives.
fn position_seed(x: i32, y: i32, z: i32) -> u64 {
    let mut h = (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as i64 as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 32)
}

impl Mesher {
    /// A mesher for these assets; loads every block texture first.
    pub fn new(assets: Arc<Assets>) -> Result<Self, cubit_assets::AssetError> {
        assets.preload_block_textures()?;
        let water_texture = assets.texture_layer("minecraft:block/water_still")?;
        let lava_texture = assets.texture_layer("minecraft:block/lava_still")?;
        Ok(Self {
            assets,
            blocks: Mutex::new(HashMap::new()),
            biomes: Mutex::new(HashMap::new()),
            water_texture,
            lava_texture,
        })
    }

    pub fn assets(&self) -> &Assets {
        &self.assets
    }

    /// Every block of the world's game version with an icon, for a palette,
    /// shown in its default state: full cubes by their top, south and east faces, as the game's
    /// inventory draws them; other blocks by a side, else their top or any
    /// face; water and lava by their still texture; blocks the game draws
    /// with shapes of its own code (chests, beds, heads) by a picture of that
    /// shape, and those without one here (signs) by their particle texture.
    /// Tinted textures carry the colour they have in a plains biome. The air
    /// blocks are left out.
    pub fn palette(&self) -> Vec<PaletteBlock> {
        let plains = self.biome("minecraft:plains");
        self.assets.block_ids().into_iter().filter_map(|id| self.palette_block(id, &plains)).collect()
    }

    /// An item's icon as the inventory draws it: a block item as its block
    /// is in the palette, other items by their flat layers. Textures not
    /// loaded before join the texture array, so take it after the icons.
    pub fn item_icon(&self, id: &str) -> PaletteIcon {
        if let Ok(Some(picture)) = self.assets.special_picture(id) {
            return PaletteIcon::Picture(picture);
        }
        match self.assets.item_icon(id) {
            Ok(cubit_assets::ItemIcon::Layers(layers)) => PaletteIcon::Flat(
                layers.into_iter().map(|(texture, tint)| IconLayer { texture, tint }).collect(),
            ),
            Ok(cubit_assets::ItemIcon::Block) => {
                let plains = self.biome("minecraft:plains");
                self.palette_block(id.to_owned(), &plains).map_or(PaletteIcon::None, |b| b.icon)
            }
            Ok(cubit_assets::ItemIcon::None) | Err(_) => PaletteIcon::None,
        }
    }

    /// One block's palette entry; `None` for air and blocks these assets
    /// cannot state.
    fn palette_block(&self, id: String, plains: &BiomeColors) -> Option<PaletteBlock> {
        // The block's default state, as the game's own icon shows it (a log
        // standing upright), where the registry knows it and these assets
        // draw it; else the first variant of its block state file.
        let default = cubit_registry::default_properties(i32::MAX, &id).map(|props| BlockState {
            name: id.clone(),
            properties: props.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        });
        let state = match default {
            Some(state) if self.info(&state).baked.problems.is_empty() => state,
            _ => self.assets.icon_state(&id).ok()?,
        };
        let info = self.info(&state);
        let layer = |q: &BakedQuad| IconLayer {
            texture: q.texture,
            tint: if q.tint >= 0 { tint_color(info.tint, plains) } else { None },
        };
        let picture = self.assets.special_picture(&id).ok().flatten().map(PaletteIcon::Picture);
        let icon = match info.baked.kind {
            BlockKind::Air => return None,
            BlockKind::Model | BlockKind::NoModel if picture.is_some() => {
                picture.unwrap_or(PaletteIcon::None)
            }
            BlockKind::Fluid => {
                let lava = info.fluid == Some(Fluid::Lava);
                let texture = if lava { self.lava_texture } else { self.water_texture };
                PaletteIcon::Flat(vec![IconLayer { texture, tint: (!lava).then_some(plains.water) }])
            }
            BlockKind::Model => {
                // The first choice of each part: what the block shows when placed.
                let quads: Vec<&BakedQuad> =
                    info.baked.parts.iter().filter_map(|g| g.first()).flat_map(|a| &a.quads).collect();
                let face = |d: Dir| -> Vec<IconLayer> {
                    quads.iter().filter(|q| q.dir == Some(d)).map(|q| layer(q)).collect()
                };
                if info.solid_cube {
                    PaletteIcon::Cube { top: face(Dir::Up), south: face(Dir::South), east: face(Dir::East) }
                } else {
                    let preference = [Dir::North, Dir::South, Dir::East, Dir::West, Dir::Up, Dir::Down];
                    match preference.iter().map(|d| face(*d)).find(|f| !f.is_empty()) {
                        Some(layers) => PaletteIcon::Flat(layers),
                        None => match quads.first() {
                            Some(q) => PaletteIcon::Flat(vec![layer(q)]),
                            None => PaletteIcon::None,
                        },
                    }
                }
            }
            BlockKind::NoModel => match self.assets.particle_layer(&state).ok().flatten() {
                Some(texture) => PaletteIcon::Flat(vec![IconLayer { texture, tint: None }]),
                None => PaletteIcon::None,
            },
        };
        Some(PaletteBlock { id, state, icon })
    }

    /// What the mesher knows of a state with every property; see
    /// [`cubit_registry::complete`] for states stored by their id alone.
    fn info(&self, state: &BlockState) -> Arc<BlockInfo> {
        if let Some(info) = self.blocks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(state) {
            return info.clone();
        }
        let baked = self.assets.bake(state).unwrap_or_else(|_| {
            Arc::new(BakedBlock {
                kind: BlockKind::NoModel,
                layer: Layer::Solid,
                parts: Vec::new(),
                occludes: [false; 6],
                culls_same: false,
                ambient_occlusion: false,
                problems: vec!["the assets could not be read".into()],
            })
        });
        let fluid = match state.name.as_str() {
            // Seagrass, kelp and bubble columns are always full of water, without a waterlogged property.
            "minecraft:water"
            | "minecraft:bubble_column"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
            | "minecraft:kelp"
            | "minecraft:kelp_plant" => Some(Fluid::Water),
            "minecraft:lava" => Some(Fluid::Lava),
            _ if state.property("waterlogged") == Some("true") => Some(Fluid::Water),
            _ => None,
        };
        let info = Arc::new(BlockInfo {
            solid_cube: baked.occludes.iter().all(|&o| o),
            baked,
            fluid,
            tint: tint_of(state),
        });
        self.blocks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(state.clone(), info.clone());
        info
    }

    fn biome(&self, name: &str) -> BiomeColors {
        if let Some(c) = self.biomes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(name) {
            return *c;
        }
        let colors = self.assets.biome_colors(name);
        self.biomes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(name.to_owned(), colors);
        colors
    }

    /// Meshes the column at `cx`, `cz`, reading it and its neighbours from `source`.
    pub fn mesh_column(&self, source: &WorldSource, cx: i32, cz: i32) -> ColumnMesh {
        let Some(center) = source.chunk(cx, cz) else { return ColumnMesh::default() };
        let neighbours: [Option<Arc<ViewChunk>>; 9] = std::array::from_fn(|i| {
            let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
            if dx == 0 && dz == 0 { Some(center.clone()) } else { source.chunk(cx + dx, cz + dz) }
        });
        self.mesh(&neighbours, cx, cz)
    }

    /// Meshes the middle of a 3 x 3 block of chunks, given row by row from
    /// the north-west (index `(dz + 1) * 3 + dx + 1`).
    pub fn mesh(&self, chunks: &[Option<Arc<ViewChunk>>; 9], cx: i32, cz: i32) -> ColumnMesh {
        let Some(center) = chunks[4].as_ref() else { return ColumnMesh::default() };
        let block_sections: Vec<i32> =
            center.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y).collect();
        let (Some(&low), Some(&high)) = (block_sections.iter().min(), block_sections.iter().max()) else {
            return ColumnMesh::default();
        };
        let base_y = low * 16;
        let height = usize::try_from((high - low + 1) * 16).unwrap_or(0);

        // Local block table: index 0 is air.
        let mut table: Vec<Arc<BlockInfo>> = vec![self.info(&BlockState::new("minecraft:air"))];
        let mut local: HashMap<BlockState, u16> = HashMap::new();
        let mut grid = Grid { ids: vec![0; 18 * 18 * (height + 2)], height };
        for (i, chunk) in chunks.iter().enumerate() {
            let Some(chunk) = chunk else { continue };
            let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
            // The range of this chunk's x and z that falls inside the padded grid.
            let range = |d: i32| match d {
                -1 => 15..16,
                0 => 0..16,
                _ => 0..1,
            };
            for section in chunk.sections() {
                let Some(blocks) = &section.blocks else { continue };
                let sy = section.y * 16 - base_y;
                if sy + 16 < -1 || sy > height as i32 {
                    continue;
                }
                let ids: Vec<u16> = blocks
                    .palette()
                    .iter()
                    .map(|state| {
                        *local.entry(state.clone()).or_insert_with_key(|state| {
                            table.push(self.info(state));
                            u16::try_from(table.len() - 1).unwrap_or(0)
                        })
                    })
                    .collect();
                for ly in 0..16 {
                    let y = sy + ly;
                    if y < -1 || y > height as i32 {
                        continue;
                    }
                    for lz in range(dz) {
                        for lx in range(dx) {
                            let palette = blocks.index((ly as usize * 16 + lz as usize) * 16 + lx as usize);
                            if let Some(g) = grid.index(lx + dx * 16, y, lz + dz * 16) {
                                grid.ids[g] = ids[palette];
                            }
                        }
                    }
                }
            }
        }

        let mut mesh = ColumnMesh { base_y, ..ColumnMesh::default() };
        let biome_at = |x: i32, y: i32, z: i32| -> BiomeColors {
            center.biome(x as usize, y + base_y, z as usize).map_or(DEFAULT_BIOME, |name| self.biome(name))
        };
        for y in 0..height as i32 {
            for z in 0..16 {
                for x in 0..16 {
                    let id = grid.get(x, y, z);
                    if id == AIR {
                        continue;
                    }
                    let info = &table[id];
                    if info.baked.kind == BlockKind::Model {
                        let seed = position_seed(cx * 16 + x, y + base_y, cz * 16 + z);
                        for (g, group) in info.baked.parts.iter().enumerate() {
                            let Some(alt) = choose(group, seed.rotate_left(g as u32 * 7)) else { continue };
                            for q in &alt.quads {
                                if let Some(c) = q.cullface {
                                    let o = dir_offset(c);
                                    let n = grid.get(x + o[0], y + o[1], z + o[2]);
                                    let ninfo = &table[n];
                                    if ninfo.baked.occludes[opposite(c).index()]
                                        || (n == id && info.baked.culls_same)
                                    {
                                        continue;
                                    }
                                }
                                self.emit(&mut mesh, &grid, &table, info, q, [x, y, z], &biome_at);
                            }
                        }
                    }
                    if let Some(fluid) = info.fluid {
                        self.emit_fluid(&mut mesh, &grid, &table, fluid, [x, y, z], &biome_at);
                    }
                }
            }
        }
        mesh
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &self,
        mesh: &mut ColumnMesh,
        grid: &Grid,
        table: &[Arc<BlockInfo>],
        info: &BlockInfo,
        q: &BakedQuad,
        [x, y, z]: [i32; 3],
        biome_at: &dyn Fn(i32, i32, i32) -> BiomeColors,
    ) {
        let tint = if q.tint >= 0 { tint_color(info.tint, &biome_at(x, y, z)) } else { None };
        let tint_bits = tint.map_or(0, |c| rgb565(c) << 12 | 1 << 28);
        let translucent = info.baked.layer == Layer::Translucent;
        if let Some(d) = q.dir
            && let Some(uvs) = full_face_uvs(q, d)
            && let Some(orientation) = uv_orientation(&uvs)
            && (0..512).contains(&y)
        {
            let ao = if info.baked.ambient_occlusion && q.shade {
                corner_occlusion(grid, table, d, [x, y, z])
            } else {
                [3; 4]
            };
            let flip = u32::from(ao[0] + ao[2] < ao[1] + ao[3]);
            let word0 = x as u32
                | (z as u32) << 4
                | (y as u32) << 8
                | (d.index() as u32) << 17
                | ao.iter().enumerate().fold(0, |acc, (i, &a)| acc | u32::from(a) << (20 + i * 2))
                | orientation << 28
                | flip << 31;
            let word1 = q.texture.min(4095) | tint_bits | u32::from(q.shade) << 29;
            if translucent {
                mesh.translucent_faces.push([word0, word1])
            } else {
                mesh.opaque_faces.push([word0, word1])
            }
            return;
        }
        let record = quad_record(q.positions, q.uvs, [x, y, z], q.texture, tint_bits, brightness(q), q.light);
        if translucent { mesh.translucent_quads.push(record) } else { mesh.opaque_quads.push(record) }
    }

    fn emit_fluid(
        &self,
        mesh: &mut ColumnMesh,
        grid: &Grid,
        table: &[Arc<BlockInfo>],
        fluid: Fluid,
        [x, y, z]: [i32; 3],
        biome_at: &dyn Fn(i32, i32, i32) -> BiomeColors,
    ) {
        let same = |id: usize| table[id].fluid == Some(fluid);
        // A fluid with the same fluid above fills its block; otherwise its surface sits at 14/16.
        let top = if same(grid.get(x, y + 1, z)) { 1.0 } else { 14.0 / 16.0 };
        let (texture, tint) = match fluid {
            Fluid::Water => (self.water_texture, Some(biome_at(x, y, z).water)),
            Fluid::Lava => (self.lava_texture, None),
        };
        let tint_bits = tint.map_or(0, |c| rgb565(c) << 12 | 1 << 28);
        for d in Dir::ALL {
            let o = dir_offset(d);
            let n = grid.get(x + o[0], y + o[1], z + o[2]);
            if same(n) || table[n].baked.occludes[opposite(d).index()] {
                continue;
            }
            let mut corners = unit_corners(d);
            for c in &mut corners {
                if c[1] > 0.5 {
                    c[1] = top;
                }
            }
            let uvs = BASE_UV.map(|[u, v]| [u, if d == Dir::Up || d == Dir::Down { v } else { v * top }]);
            let fake = BakedQuad {
                positions: corners,
                uvs,
                texture,
                dir: Some(d),
                normal: d.normal(),
                cullface: Some(d),
                tint: 0,
                shade: true,
                shade_dir: Some(d),
                light: 0,
            };
            let record = quad_record(corners, uvs, [x, y, z], texture, tint_bits, brightness(&fake), 0);
            match fluid {
                Fluid::Water => mesh.translucent_quads.push(record),
                Fluid::Lava => mesh.opaque_quads.push(record),
            }
        }
    }
}

fn choose(group: &[cubit_assets::Alternative], seed: u64) -> Option<&cubit_assets::Alternative> {
    let total: u64 = group.iter().map(|a| u64::from(a.weight)).sum();
    if total == 0 {
        return group.first();
    }
    let mut pick = seed % total;
    for a in group {
        let w = u64::from(a.weight);
        if pick < w {
            return Some(a);
        }
        pick -= w;
    }
    group.last()
}

/// The game's directional shading: up 1, down 0.5, north and south 0.8,
/// west and east 0.6, blended for faces at an angle.
fn brightness(q: &BakedQuad) -> u8 {
    if !q.shade {
        return 255;
    }
    let n = q.shade_dir.map_or(q.normal, Dir::normal);
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    let (x, y, z) = (n[0] / len, n[1] / len, n[2] / len);
    let vertical = if y >= 0.0 { y * 1.0 } else { -y * 0.5 };
    let shade = x * x * 0.6 + z * z * 0.8 + y * y * (vertical / y.abs().max(1e-6));
    (shade.clamp(0.0, 1.0) * 255.0) as u8
}

/// Ambient occlusion of a full face's four corners, from the solid cubes
/// around the block in front of it: 3 when open, down to 0.
fn corner_occlusion(grid: &Grid, table: &[Arc<BlockInfo>], d: Dir, [x, y, z]: [i32; 3]) -> [u8; 4] {
    let n = dir_offset(d);
    let front = [x + n[0], y + n[1], z + n[2]];
    let solid = |p: [i32; 3]| table[grid.get(p[0], p[1], p[2])].solid_cube;
    let axis = match d {
        Dir::Down | Dir::Up => 1,
        Dir::North | Dir::South => 2,
        Dir::West | Dir::East => 0,
    };
    let tangents: Vec<usize> = (0..3).filter(|&a| a != axis).collect();
    unit_corners(d).map(|c| {
        let step = |a: usize| if c[a] > 0.5 { 1 } else { -1 };
        let mut s1 = front;
        s1[tangents[0]] += step(tangents[0]);
        let mut s2 = front;
        s2[tangents[1]] += step(tangents[1]);
        let mut corner = s1;
        corner[tangents[1]] += step(tangents[1]);
        let (a, b, c) = (solid(s1), solid(s2), solid(corner));
        if a && b { 0 } else { 3 - u8::from(a) - u8::from(b) - u8::from(c) }
    })
}

fn quad_record(
    positions: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
    [x, y, z]: [i32; 3],
    texture: u32,
    tint_bits: u32,
    brightness: u8,
    light: u8,
) -> [u32; QUAD_WORDS] {
    let pos = |v: f32, offset: i32| (((v + offset as f32 + 8.0) * 128.0).round().clamp(0.0, 65535.0)) as u32;
    let tex = |v: f32| (((v + 2.0) * 8192.0).round().clamp(0.0, 65535.0)) as u32;
    let mut r = [0u32; QUAD_WORDS];
    for i in 0..4 {
        let p = positions[i];
        r[i * 3] = pos(p[0], x) | pos(p[2], z) << 16;
        r[i * 3 + 1] = pos(p[1], y) | tex(uvs[i][0]) << 16;
        r[i * 3 + 2] = tex(uvs[i][1]);
    }
    r[12] = texture.min(4095) | tint_bits;
    r[13] = u32::from(brightness) | u32::from(light.min(15)) << 8;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientations_round_trip() {
        assert_eq!(uv_orientation(&BASE_UV), Some(0));
        let rotated: [[f32; 2]; 4] = std::array::from_fn(|i| BASE_UV[(i + 1) % 4]);
        assert_eq!(uv_orientation(&rotated), Some(1));
        let mirrored: [[f32; 2]; 4] = std::array::from_fn(|i| [1.0 - BASE_UV[i][0], BASE_UV[i][1]]);
        assert_eq!(uv_orientation(&mirrored), Some(4));
        assert_eq!(uv_orientation(&[[0.0, 0.0], [0.0, 0.5], [1.0, 0.5], [1.0, 0.0]]), None);
    }

    #[test]
    fn shading_matches_the_game() {
        let q = |d: Dir| BakedQuad {
            positions: unit_corners(d),
            uvs: BASE_UV,
            texture: 0,
            dir: Some(d),
            normal: d.normal(),
            cullface: Some(d),
            tint: -1,
            shade: true,
            shade_dir: Some(d),
            light: 0,
        };
        assert_eq!(brightness(&q(Dir::Up)), 255);
        assert_eq!(brightness(&q(Dir::Down)), 127);
        assert_eq!(brightness(&q(Dir::North)), 204);
        assert_eq!(brightness(&q(Dir::East)), 153);
    }

    #[test]
    fn rotated_full_faces_are_recognised() {
        let q = |positions, uvs| BakedQuad {
            positions,
            uvs,
            texture: 0,
            dir: Some(Dir::East),
            normal: Dir::East.normal(),
            cullface: Some(Dir::East),
            tint: -1,
            shade: true,
            shade_dir: Some(Dir::East),
            light: 0,
        };
        let c = unit_corners(Dir::East);
        let shifted = [c[1], c[2], c[3], c[0]];
        let uvs = [BASE_UV[1], BASE_UV[2], BASE_UV[3], BASE_UV[0]];
        assert_eq!(full_face_uvs(&q(shifted, uvs), Dir::East), Some(BASE_UV));
        let half = c.map(|p| [p[0], p[1] * 0.5, p[2]]);
        assert_eq!(full_face_uvs(&q(half, BASE_UV), Dir::East), None);
    }

    #[test]
    fn colours_pack_to_565() {
        assert_eq!(rgb565(0xFFFFFF), 0xFFFF);
        assert_eq!(rgb565(0xFF0000), 0xF800);
    }
}
