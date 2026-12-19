//! Block models, block states and textures from an installed Minecraft client.
//!
//! Cubit never ships the game's art. [`Assets`] reads it from the client jar
//! the player already has, resolves a [`BlockState`] to its model through the
//! block state file (variants or multipart), merges the model with its
//! parents and bakes it into quads ready for meshing. Textures are decoded
//! once and numbered as layers of a texture array.
//!
//! Some blocks have no block model in the game either: water and lava are
//! drawn by the fluid renderer, and chests, signs, beds and similar blocks by
//! entity renderers. [`BlockKind`] says which kind a state is, so the
//! renderer can treat them on purpose instead of drawing nothing by accident.

// Block state files store numbers as JSON doubles: small rotations and weights.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use cubit_json as json;
mod model;
mod png;
pub mod skins;
pub mod special;
pub mod upgrade;
mod zip;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cubit_chunk::BlockState;

pub use json::{Json, parse as parse_json};
pub use model::{Dir, Quad};
pub use png::{Image, decode as decode_png};
pub use zip::Archive;

use model::{MISSING_TEXTURE, Model, ModelTransform, TextureDef, parse_elements, resource, resource_path};

/// Why assets could not be read.
#[derive(Debug)]
pub enum AssetError {
    Io(PathBuf, std::io::Error),
    Archive(String),
    /// A file of the game's assets is not in the expected form.
    Asset {
        path: String,
        reason: String,
    },
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, e) => write!(f, "{}: {e}", path.display()),
            Self::Archive(reason) => f.write_str(reason),
            Self::Asset { path, reason } => write!(f, "{path}: {reason}"),
        }
    }
}

impl std::error::Error for AssetError {}

/// How a block is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// Air, cave air and void air: nothing to draw.
    Air,
    /// Drawn from its block model.
    Model,
    /// Water or lava, drawn by the fluid renderer.
    Fluid,
    /// No model faces: drawn by an entity renderer in the game (chests,
    /// signs, beds, banners, heads), or invisible (barriers, light blocks).
    NoModel,
}

/// The render pass a block belongs to, from its textures' transparency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    /// Fully opaque textures.
    Solid,
    /// Pixels either fully opaque or fully clear, such as leaves and glass.
    Cutout,
    /// Partly transparent pixels, such as stained glass and ice.
    Translucent,
}

/// A quad with its texture as a layer of the texture array.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub texture: u32,
    pub dir: Option<Dir>,
    pub normal: [f32; 3],
    pub cullface: Option<Dir>,
    pub tint: i32,
    pub shade: bool,
    /// The direction its shading follows, when axis-aligned.
    pub shade_dir: Option<Dir>,
    /// Light it emits, 0 to 15.
    pub light: u8,
}

/// One choice of a block state's model: a weighted alternative, as in
/// variants with several models. Meshing picks one per position.
#[derive(Clone, Debug, PartialEq)]
pub struct Alternative {
    pub weight: u32,
    pub quads: Vec<BakedQuad>,
    /// The model's element boxes in block units, for picking; see
    /// `model::element_boxes`.
    pub boxes: Vec<[[f32; 3]; 2]>,
}

/// A block state ready to mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedBlock {
    pub kind: BlockKind,
    pub layer: Layer,
    /// Groups of alternatives; meshing takes one alternative from each group
    /// (one group for variants, one per matching part for multipart).
    pub parts: Vec<Vec<Alternative>>,
    /// For each direction: the block covers that whole side with opaque faces,
    /// so a neighbour's face against it is hidden.
    pub occludes: [bool; 6],
    /// A full cube of see-through faces that hides faces against the same
    /// block, as glass does. Leaves do not, as in the game's fancy graphics.
    pub culls_same: bool,
    pub ambient_occlusion: bool,
    /// Problems found while resolving the state, such as a missing texture.
    pub problems: Vec<String>,
}

/// The block's textures as layers of one texture array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureArray {
    /// Width and height of every layer.
    pub size: u32,
    /// RGBA for each layer, `size * size * 4` bytes each.
    pub layers: Vec<Vec<u8>>,
    /// The texture id of each layer.
    pub names: Vec<String>,
}

/// A model reference from a block state file: model, x, y, uvlock, weight.
type ModelRef = (String, i32, i32, bool, u32);

/// Layer 0: the game's missing texture, magenta and black.
const MISSING: &str = MISSING_TEXTURE;

#[derive(Default)]
struct Cache {
    models: HashMap<String, Arc<Model>>,
    states: HashMap<String, Arc<Json>>,
    baked: HashMap<BlockState, Arc<BakedBlock>>,
    texture_ids: HashMap<String, u32>,
    textures: Vec<(String, Image, Layer)>,
}

/// The game's assets from one or more archives, searched in order.
pub struct Assets {
    archives: Vec<Archive>,
    cache: Mutex<Cache>,
}

impl fmt::Debug for Assets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Assets").field("archives", &self.archives.len()).finish_non_exhaustive()
    }
}

fn layer_of(image: &Image) -> Layer {
    let mut cutout = false;
    for a in image.rgba.as_chunks::<4>().0.iter().map(|p| p[3]) {
        match a {
            255 => {}
            0 => cutout = true,
            _ => return Layer::Translucent,
        }
    }
    if cutout { Layer::Cutout } else { Layer::Solid }
}

fn missing_image() -> Image {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            rgba.extend_from_slice(if (x < 8) == (y < 8) { &[248, 0, 248, 255] } else { &[0, 0, 0, 255] });
        }
    }
    Image { width: 16, height: 16, rgba }
}

fn condition_value(json: &Json) -> String {
    match json {
        Json::String(s) => s.clone(),
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => format!("{n}"),
        _ => String::new(),
    }
}

/// Multipart `when`: properties with `a|b` alternatives, or OR / AND lists.
fn matches_when(when: &Json, state: &BlockState) -> bool {
    if let Some(any) = when.get("OR").and_then(Json::as_array) {
        return any.iter().any(|w| matches_when(w, state));
    }
    if let Some(all) = when.get("AND").and_then(Json::as_array) {
        return all.iter().all(|w| matches_when(w, state));
    }
    when.as_object().unwrap_or(&[]).iter().all(|(key, value)| {
        let value = condition_value(value);
        let (negate, value) = match value.strip_prefix('!') {
            Some(rest) => (true, rest.to_owned()),
            None => (false, value),
        };
        let found = state.property(key).is_some_and(|v| value.split('|').any(|alt| alt == v));
        found != negate
    })
}

/// Variant keys: `facing=east,half=top`, or empty for every state.
fn matches_variant(key: &str, state: &BlockState) -> bool {
    key.split(',')
        .filter(|c| !c.is_empty() && *c != "normal")
        .all(|c| c.split_once('=').is_some_and(|(k, v)| state.property(k) == Some(v)))
}

impl Assets {
    /// Opens a client jar; further archives, such as resource packs, can be
    /// put in front with [`Assets::with_archives`].
    pub fn open(jar: &Path) -> Result<Self, AssetError> {
        Ok(Self::with_archives(vec![Archive::open(jar)?]))
    }

    /// Assets from archives searched in order, the first match winning.
    pub fn with_archives(archives: Vec<Archive>) -> Self {
        let assets = Self { archives, cache: Mutex::new(Cache::default()) };
        assets.lock().textures.push((MISSING.to_owned(), missing_image(), Layer::Solid));
        assets.lock().texture_ids.insert(MISSING.to_owned(), 0);
        assets
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, AssetError> {
        for archive in &self.archives {
            if let Some(bytes) = archive.read(path)? {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    fn json(&self, path: &str) -> Result<Option<Json>, AssetError> {
        match self.read(path)? {
            Some(bytes) => json::parse(&bytes)
                .map(Some)
                .map_err(|reason| AssetError::Asset { path: path.to_owned(), reason }),
            None => Ok(None),
        }
    }

    /// A model with its parents merged, or `None` when a file is missing.
    fn model(&self, id: &str) -> Result<Option<Arc<Model>>, AssetError> {
        let id = resource(id);
        if let Some(m) = self.lock().models.get(&id) {
            return Ok(Some(m.clone()));
        }
        // Walk up the parent chain, then merge from the root down.
        let mut chain = Vec::new();
        let mut next = Some(id.clone());
        while let Some(current) = next.take() {
            if chain.len() > 32 {
                return Err(AssetError::Asset { path: id, reason: "parent chain too long".into() });
            }
            // `item/generated` names its parent `builtin/generated`, without a namespace.
            if resource(&current).starts_with("minecraft:builtin/") {
                break;
            }
            let path = resource_path(&current, "models", ".json");
            let Some(doc) = self.json(&path)? else { return Ok(None) };
            next = doc.get("parent").and_then(Json::as_str).map(str::to_owned);
            chain.push((path, doc));
        }
        let mut model = Model { ambient_occlusion: true, ..Model::default() };
        for (path, doc) in chain.iter().rev() {
            for (name, value) in doc.get("textures").and_then(Json::as_object).unwrap_or(&[]) {
                // A plain id or reference, or since 26.1 {"sprite": ..., "force_translucent": ...}.
                let def = match value {
                    Json::String(v) => Some(TextureDef { value: v.clone(), force_translucent: false }),
                    Json::Object(_) => value.get("sprite").and_then(Json::as_str).map(|sprite| TextureDef {
                        value: sprite.to_owned(),
                        force_translucent: value
                            .get("force_translucent")
                            .and_then(Json::as_bool)
                            .unwrap_or(false),
                    }),
                    _ => None,
                };
                if let Some(def) = def {
                    model.textures.insert(name.clone(), def);
                }
            }
            if let Some(elements) = doc.get("elements") {
                model.elements = parse_elements(elements)
                    .map_err(|reason| AssetError::Asset { path: path.clone(), reason })?;
            }
            if let Some(ao) = doc.get("ambientocclusion").and_then(Json::as_bool) {
                model.ambient_occlusion = ao;
            }
        }
        let model = Arc::new(model);
        self.lock().models.insert(id, model.clone());
        Ok(Some(model))
    }

    fn block_state_file(&self, name: &str) -> Result<Option<Arc<Json>>, AssetError> {
        if let Some(doc) = self.lock().states.get(name) {
            return Ok(Some(doc.clone()));
        }
        let Some(doc) = self.json(&resource_path(name, "blockstates", ".json"))? else { return Ok(None) };
        let doc = Arc::new(doc);
        self.lock().states.insert(name.to_owned(), doc.clone());
        Ok(Some(doc))
    }

    /// How an item's inventory icon is drawn, from its model: since 1.21.4
    /// the model its item definition (`items/<name>.json`) chooses when
    /// nothing is special about the stack, before that `models/item/<name>`.
    /// A model of flat layers (`item/generated` and its kin) gives those
    /// layers with the tint the game gives each by default; a model with
    /// elements is a block's; else its particle texture stands for it.
    pub fn item_icon(&self, item: &str) -> Result<ItemIcon, AssetError> {
        let name = item.strip_prefix("minecraft:").unwrap_or(item);
        let (model_id, tints) = match self.json(&format!("assets/minecraft/items/{name}.json"))? {
            Some(def) => match def.get("model").and_then(item_model) {
                Some(found) => found,
                None => return Ok(ItemIcon::None),
            },
            None => (format!("minecraft:item/{name}"), Vec::new()),
        };
        let Some(model) = self.model(&model_id)? else { return Ok(ItemIcon::None) };
        if !model.elements.is_empty() {
            return Ok(ItemIcon::Block);
        }
        let mut layers = Vec::new();
        for i in 0..5 {
            let Some(sprite) = model::resolve_texture(&model.textures, &format!("#layer{i}")) else { break };
            let tint = tints.get(i).copied().flatten().or_else(|| older_default_tint(name, i));
            layers.push((self.texture_layer(&sprite.id)?, tint));
        }
        if layers.is_empty()
            && let Some(sprite) = model::resolve_texture(&model.textures, "#particle")
        {
            layers.push((self.texture_layer(&sprite.id)?, None));
        }
        Ok(if layers.is_empty() { ItemIcon::None } else { ItemIcon::Layers(layers) })
    }

    /// The layer number of a texture, loading it on first use. Missing or
    /// unreadable textures get layer 0, the missing texture.
    fn texture(&self, id: &str, problems: &mut Vec<String>) -> Result<(u32, Layer), AssetError> {
        {
            let cache = self.lock();
            if let Some(&layer) = cache.texture_ids.get(id) {
                return Ok((layer, cache.textures[layer as usize].2));
            }
        }
        let path = resource_path(id, "textures", ".png");
        let image = match self.read(&path)? {
            None => {
                problems.push(format!("texture {id} is missing"));
                return Ok((0, Layer::Solid));
            }
            Some(bytes) => match png::decode(&bytes) {
                Ok(image) => image,
                Err(e) => {
                    problems.push(format!("texture {id}: {e}"));
                    return Ok((0, Layer::Solid));
                }
            },
        };
        // Animated textures stack square frames vertically; the first frame stands for all.
        let frame = image.width as usize;
        let image = if image.height > image.width {
            Image { width: image.width, height: image.width, rgba: image.rgba[..frame * frame * 4].to_vec() }
        } else {
            image
        };
        let layer_kind = layer_of(&image);
        let mut cache = self.lock();
        // Another thread may have loaded it meanwhile.
        if let Some(&layer) = cache.texture_ids.get(id) {
            return Ok((layer, cache.textures[layer as usize].2));
        }
        let layer = u32::try_from(cache.textures.len()).unwrap_or(u32::MAX);
        cache.textures.push((id.to_owned(), image, layer_kind));
        cache.texture_ids.insert(id.to_owned(), layer);
        Ok((layer, layer_kind))
    }

    /// Resolves and bakes a block state. Cached per state.
    pub fn bake(&self, state: &BlockState) -> Result<Arc<BakedBlock>, AssetError> {
        if let Some(b) = self.lock().baked.get(state) {
            return Ok(b.clone());
        }
        let baked = Arc::new(self.bake_uncached(state)?);
        self.lock().baked.insert(state.clone(), baked.clone());
        Ok(baked)
    }

    fn bake_uncached(&self, state: &BlockState) -> Result<BakedBlock, AssetError> {
        let mut block = BakedBlock {
            kind: BlockKind::Model,
            layer: Layer::Solid,
            parts: Vec::new(),
            occludes: [false; 6],
            culls_same: false,
            ambient_occlusion: true,
            problems: Vec::new(),
        };
        if matches!(state.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") {
            block.kind = BlockKind::Air;
            return Ok(block);
        }
        if matches!(state.name.as_str(), "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column") {
            block.kind = BlockKind::Fluid;
            block.layer = if state.name == "minecraft:lava" { Layer::Solid } else { Layer::Translucent };
            return Ok(block);
        }
        // A state saved by an older version, in the form these assets know.
        let has_file = |name: &str| self.block_state_file(name).ok().flatten().is_some();
        let walls_use_heights = |name: &str| {
            self.read(&resource_path(name, "blockstates", ".json")).ok().flatten().is_some_and(|b| {
                let text = String::from_utf8_lossy(&b);
                text.contains("\"low\"") || text.contains("|low") || text.contains("low|")
            })
        };
        if let Some(newer) = upgrade::upgrade(state, has_file, walls_use_heights) {
            return Ok((*self.bake(&newer)?).clone());
        }
        let Some(file) = self.block_state_file(&state.name)? else {
            block.problems.push(format!("no block state file for {}", state.name));
            block.parts.push(vec![self.missing_cube()?]);
            return Ok(block);
        };

        let mut groups: Vec<Vec<ModelRef>> = Vec::new();
        let alternatives = |json: &Json| -> Vec<ModelRef> {
            let one = |v: &Json| {
                (
                    v.get("model").and_then(Json::as_str).unwrap_or("").to_owned(),
                    v.get("x").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                    v.get("y").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                    v.get("uvlock").and_then(Json::as_bool).unwrap_or(false),
                    v.get("weight").and_then(Json::as_f64).map_or(1, |w| w.max(1.0) as u32),
                )
            };
            match json.as_array() {
                Some(items) => items.iter().map(one).collect(),
                None => vec![one(json)],
            }
        };
        if let Some(variants) = file.get("variants").and_then(Json::as_object) {
            match variants.iter().find(|(key, _)| matches_variant(key, state)) {
                Some((_, value)) => groups.push(alternatives(value)),
                None => block.problems.push(format!("no variant matches {state}")),
            }
        } else if let Some(parts) = file.get("multipart").and_then(Json::as_array) {
            for part in parts {
                if part.get("when").is_none_or(|w| matches_when(w, state))
                    && let Some(apply) = part.get("apply")
                {
                    groups.push(alternatives(apply));
                }
            }
        } else {
            block
                .problems
                .push(format!("block state file for {} has neither variants nor multipart", state.name));
        }

        let mut ambient = true;
        for group in groups {
            let mut alts = Vec::new();
            for (model_id, x, y, uvlock, weight) in group {
                let Some(model) = self.model(&model_id)? else {
                    block.problems.push(format!("model {model_id} is missing"));
                    continue;
                };
                ambient &= model.ambient_occlusion;
                let mut bake_problems = Vec::new();
                let transform = ModelTransform::new(x, y, uvlock);
                let quads = model::bake(&model, &transform, &mut bake_problems);
                let boxes = model::element_boxes(&model, &transform);
                block.problems.extend(bake_problems.into_iter().map(|p| format!("{model_id}: {p}")));
                let mut baked = Vec::with_capacity(quads.len());
                for q in quads {
                    let (texture, layer) = self.texture(&q.texture, &mut block.problems)?;
                    let layer = if q.force_translucent { Layer::Translucent } else { layer };
                    block.layer = block.layer.max(layer);
                    baked.push(BakedQuad {
                        positions: q.positions,
                        uvs: q.uvs,
                        texture,
                        dir: q.dir,
                        normal: q.normal,
                        cullface: q.cullface,
                        tint: q.tint,
                        shade: q.shade,
                        shade_dir: q.shade_dir,
                        light: q.light,
                    });
                }
                alts.push(Alternative { weight, quads: baked, boxes });
            }
            if !alts.is_empty() {
                block.parts.push(alts);
            }
        }
        block.ambient_occlusion = ambient;
        if block.parts.iter().all(|g| g.iter().all(|a| a.quads.is_empty())) {
            block.kind = BlockKind::NoModel;
        }
        self.compute_occlusion(&mut block);
        Ok(block)
    }

    fn missing_cube(&self) -> Result<Alternative, AssetError> {
        let mut model = Model { ambient_occlusion: true, ..Model::default() };
        model.textures.insert("all".into(), TextureDef { value: MISSING.into(), force_translucent: false });
        let json = json::parse(
            br##"[{"from":[0,0,0],"to":[16,16,16],"faces":{"down":{"texture":"#all","cullface":"down"},"up":{"texture":"#all","cullface":"up"},"north":{"texture":"#all","cullface":"north"},"south":{"texture":"#all","cullface":"south"},"west":{"texture":"#all","cullface":"west"},"east":{"texture":"#all","cullface":"east"}}}]"##,
        )
        .map_err(|reason| AssetError::Asset { path: "missing".into(), reason })?;
        model.elements =
            parse_elements(&json).map_err(|reason| AssetError::Asset { path: "missing".into(), reason })?;
        let quads = model::bake(&model, &ModelTransform::new(0, 0, false), &mut Vec::new());
        Ok(Alternative {
            weight: 1,
            boxes: vec![[[0.0; 3], [1.0; 3]]],
            quads: quads
                .into_iter()
                .map(|q| BakedQuad {
                    positions: q.positions,
                    uvs: q.uvs,
                    texture: 0,
                    dir: q.dir,
                    normal: q.normal,
                    cullface: q.cullface,
                    tint: -1,
                    shade: true,
                    shade_dir: q.dir,
                    light: 0,
                })
                .collect(),
        })
    }

    /// A side is covered when the first alternative of some group has a quad
    /// on that side's plane spanning the whole square.
    fn compute_occlusion(&self, block: &mut BakedBlock) {
        let cache = self.lock();
        let opaque = |t: u32| cache.textures.get(t as usize).is_some_and(|(_, _, l)| *l == Layer::Solid);
        let mut covered = [false; 6];
        let mut full_faces = [false; 6];
        for group in &block.parts {
            let Some(first) = group.first() else { continue };
            for q in &first.quads {
                let Some(d) = q.cullface.filter(|&c| Some(c) == q.dir) else { continue };
                let axis = match d {
                    Dir::Down | Dir::Up => 1,
                    Dir::North | Dir::South => 2,
                    Dir::West | Dir::East => 0,
                };
                let plane = if matches!(d, Dir::Up | Dir::South | Dir::East) { 1.0 } else { 0.0 };
                let on_plane = q.positions.iter().all(|p| (p[axis] - plane).abs() < 1e-4);
                let others: Vec<usize> = (0..3).filter(|&a| a != axis).collect();
                let spans = others.iter().all(|&a| {
                    let lo = q.positions.iter().map(|p| p[a]).fold(f32::INFINITY, f32::min);
                    let hi = q.positions.iter().map(|p| p[a]).fold(f32::NEG_INFINITY, f32::max);
                    lo <= 1e-4 && hi >= 1.0 - 1e-4
                });
                if on_plane && spans {
                    full_faces[d.index()] = true;
                    if opaque(q.texture) {
                        covered[d.index()] = true;
                    }
                }
            }
        }
        block.occludes = covered;
        let full_cube = full_faces.iter().all(|&f| f);
        block.culls_same = full_cube && block.layer != Layer::Solid && !block.parts.is_empty();
        drop(cache);
    }

    /// Every texture loaded so far, as layers of one size. Smaller textures
    /// are scaled up by whole pixels; layer 0 is the missing texture.
    pub fn texture_array(&self) -> TextureArray {
        let cache = self.lock();
        let size = cache.textures.iter().map(|(_, i, _)| i.width.max(i.height)).max().unwrap_or(16);
        let layers = cache
            .textures
            .iter()
            .map(|(_, image, _)| {
                let mut out = vec![0u8; (size * size * 4) as usize];
                for y in 0..size {
                    for x in 0..size {
                        let sx = x * image.width / size;
                        let sy = y * image.height / size;
                        let from = ((sy * image.width + sx) * 4) as usize;
                        let to = ((y * size + x) * 4) as usize;
                        out[to..to + 4].copy_from_slice(&image.rgba[from..from + 4]);
                    }
                }
                out
            })
            .collect();
        TextureArray { size, layers, names: cache.textures.iter().map(|(n, _, _)| n.clone()).collect() }
    }
}

/// How an item's inventory icon is drawn; see [`Assets::item_icon`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemIcon {
    /// Flat layers, bottom first: a texture layer and the RGB tint the game
    /// gives it by default.
    Layers(Vec<(u32, Option<u32>)>),
    /// A block's model: drawn as the block is in a palette.
    Block,
    /// Nothing these assets can draw.
    None,
}

/// The model an item definition's model chooses for a plain stack, with its
/// layers' tints: the case for nothing special (a select's fallback, a
/// condition's false, a dispatch's fallback), a composite's first, a
/// special model's base.
fn item_model(json: &Json) -> Option<(String, Vec<Option<u32>>)> {
    let kind = json.get("type").and_then(Json::as_str).unwrap_or("minecraft:model");
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "model" => {
            let id = json.get("model").and_then(Json::as_str)?.to_owned();
            let tints = json
                .get("tints")
                .and_then(Json::as_array)
                .map(|list| list.iter().map(default_tint).collect())
                .unwrap_or_default();
            Some((id, tints))
        }
        // The inventory's own case where a model tells places apart, as the trident's does.
        "select" => json
            .get("cases")
            .and_then(Json::as_array)
            .and_then(|cases| {
                let gui = |w: &Json| w.as_str() == Some("gui");
                cases.iter().find(|c| {
                    c.get("when").is_some_and(|w| gui(w) || w.as_array().is_some_and(|l| l.iter().any(gui)))
                })
            })
            .and_then(|c| c.get("model"))
            .or_else(|| json.get("fallback"))
            .and_then(item_model)
            .or_else(|| json.get("cases")?.as_array()?.first()?.get("model").and_then(item_model)),
        "condition" => json.get("on_false").and_then(item_model),
        "range_dispatch" => json
            .get("fallback")
            .and_then(item_model)
            .or_else(|| json.get("entries")?.as_array()?.first()?.get("model").and_then(item_model)),
        "composite" => json.get("models")?.as_array()?.first().and_then(item_model),
        "special" => Some((json.get("base").and_then(Json::as_str)?.to_owned(), Vec::new())),
        _ => None,
    }
}

/// A tint source's colour for a plain stack: its `default`, or a constant's
/// `value`, as RGB.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Colours are 32-bit ARGB numbers in JSON.
fn default_tint(source: &Json) -> Option<u32> {
    let n = source.get("default").or_else(|| source.get("value")).and_then(Json::as_f64)?;
    Some((n as i64 as u32) & 0x00FF_FFFF)
}

/// Before 1.21.4 tints were the game's code, not its assets. The one a
/// plain stack shows that the eye misses most: leather armour's brown.
fn older_default_tint(name: &str, layer: usize) -> Option<u32> {
    (layer == 0 && name.starts_with("leather_") && !name.ends_with("horse_armor")).then_some(0x00A0_6540)
}

/// A biome's colours, as the game computes them for tinted blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiomeColors {
    /// RGB of grass, short grass, ferns and sugar cane.
    pub grass: u32,
    /// RGB of most leaves and vines.
    pub foliage: u32,
    /// RGB of leaf litter (since 1.21.5).
    pub dry_foliage: u32,
    /// RGB of water.
    pub water: u32,
}

/// Plains, used when a biome's data is not available.
pub const DEFAULT_BIOME: BiomeColors =
    BiomeColors { grass: 0x91BD59, foliage: 0x77AB2F, dry_foliage: 0xA0A69C, water: 0x3F76E4 };

fn color_value(json: Option<&Json>) -> Option<u32> {
    match json? {
        Json::String(s) => u32::from_str_radix(s.strip_prefix('#')?, 16).ok(),
        Json::Number(n) => Some(*n as u32 & 0xFF_FFFF),
        _ => None,
    }
}

impl Assets {
    fn colormap(&self, name: &str) -> Option<Image> {
        let bytes = self.read(&format!("assets/minecraft/textures/colormap/{name}.png")).ok().flatten()?;
        png::decode(&bytes).ok().filter(|i| i.width == 256 && i.height == 256)
    }

    /// The colours of a biome such as `minecraft:swamp`, from its data file
    /// and the colour maps, with the game's grass modifiers. Falls back to
    /// plains when the data is not in these assets.
    ///
    /// The swamp's grass varies with a noise function in the game; here it
    /// takes the colour that covers most of a swamp.
    pub fn biome_colors(&self, biome: &str) -> BiomeColors {
        let id = resource(biome);
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
        let Some(doc) = self.json(&format!("data/{ns}/worldgen/biome/{path}.json")).ok().flatten() else {
            return DEFAULT_BIOME;
        };
        let temperature = doc.get("temperature").and_then(Json::as_f64).unwrap_or(0.8).clamp(0.0, 1.0);
        let downfall =
            doc.get("downfall").and_then(Json::as_f64).unwrap_or(0.4).clamp(0.0, 1.0) * temperature;
        let lookup = |map: Option<Image>, fallback: u32| {
            let Some(map) = map else { return fallback };
            let x = ((1.0 - temperature) * 255.0) as usize;
            let y = ((1.0 - downfall) * 255.0) as usize;
            let i = (y.min(255) * 256 + x.min(255)) * 4;
            u32::from(map.rgba[i]) << 16 | u32::from(map.rgba[i + 1]) << 8 | u32::from(map.rgba[i + 2])
        };
        let effects = doc.get("effects");
        let get = |key: &str| effects.and_then(|e| color_value(e.get(key)));
        let mut grass =
            get("grass_color").unwrap_or_else(|| lookup(self.colormap("grass"), DEFAULT_BIOME.grass));
        match effects.and_then(|e| e.get("grass_color_modifier")).and_then(Json::as_str) {
            Some("dark_forest") => grass = ((grass & 0xFE_FEFE) + 0x28_340A) >> 1,
            Some("swamp") => grass = 0x6A_7039,
            _ => {}
        }
        BiomeColors {
            grass,
            foliage: get("foliage_color")
                .unwrap_or_else(|| lookup(self.colormap("foliage"), DEFAULT_BIOME.foliage)),
            dry_foliage: get("dry_foliage_color")
                .unwrap_or_else(|| lookup(self.colormap("dry_foliage"), DEFAULT_BIOME.dry_foliage)),
            water: get("water_color").unwrap_or(DEFAULT_BIOME.water),
        }
    }
}

/// What the game's `place` command (1.19 on) can put into a world, as the
/// built-in data pack of a version names them, each list sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldgenIds {
    /// Configured features (`data/<ns>/worldgen/configured_feature/`, since
    /// 26.1 `worldgen/feature/`): trees, ores, lakes, plants, such as
    /// `minecraft:oak`.
    pub features: Vec<String>,
    /// Structures (`worldgen/structure/`, before 1.19
    /// `configured_structure_feature/`): villages, temples, such as
    /// `minecraft:village_plains`.
    pub structures: Vec<String>,
    /// Structure templates (`data/<ns>/structure/`, before 1.21
    /// `structures/`): the pieces structures are made of, such as
    /// `minecraft:igloo/top`.
    pub templates: Vec<String>,
}

impl Assets {
    /// The features, structures and templates of the first archive, the
    /// world's own game version.
    pub fn worldgen_ids(&self) -> WorldgenIds {
        let mut ids = WorldgenIds::default();
        let Some(first) = self.archives.first() else { return ids };
        for name in first.names() {
            let Some((ns, rest)) = name.strip_prefix("data/").and_then(|r| r.split_once('/')) else {
                continue;
            };
            let id = |path: &str| format!("{ns}:{path}");
            if let Some(path) = rest
                .strip_prefix("worldgen/configured_feature/")
                .or_else(|| rest.strip_prefix("worldgen/feature/"))
                .and_then(|p| p.strip_suffix(".json"))
            {
                ids.features.push(id(path));
            } else if let Some(path) = rest
                .strip_prefix("worldgen/structure/")
                .or_else(|| rest.strip_prefix("worldgen/configured_structure_feature/"))
                .and_then(|p| p.strip_suffix(".json"))
            {
                ids.structures.push(id(path));
            } else if let Some(path) = rest
                .strip_prefix("structure/")
                .or_else(|| rest.strip_prefix("structures/"))
                .and_then(|p| p.strip_suffix(".nbt"))
            {
                ids.templates.push(id(path));
            }
        }
        for list in [&mut ids.features, &mut ids.structures, &mut ids.templates] {
            list.sort_unstable();
            list.dedup();
        }
        ids
    }

    /// The blocks of the first archive, the world's own game version, by the
    /// block state files it has: every block of that version, sorted. Later
    /// archives fill in assets only and add no blocks.
    pub fn block_ids(&self) -> Vec<String> {
        let Some(first) = self.archives.first() else { return Vec::new() };
        let mut ids: Vec<String> = first
            .names()
            .filter_map(|n| {
                let (ns, rest) = n.strip_prefix("assets/")?.split_once("/blockstates/")?;
                Some(format!("{ns}:{}", rest.strip_suffix(".json")?))
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// The block tags of the first archive, the world's own game version,
    /// from its built-in data pack (`data/<namespace>/tags/block/`, before
    /// 1.21 `tags/blocks/`): for each block, the tags that hold it, with
    /// tags inside tags followed, such as `minecraft:logs` and
    /// `minecraft:mineable/axe`. Optional entries count as present.
    pub fn block_tags(&self) -> Result<BTreeMap<String, Vec<String>>, AssetError> {
        let Some(first) = self.archives.first() else { return Ok(BTreeMap::new()) };
        let mut tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let names: Vec<String> = first.names().map(str::to_owned).collect();
        for name in names {
            let Some((ns, rest)) = name.strip_prefix("data/").and_then(|r| r.split_once('/')) else {
                continue;
            };
            let Some(tag) = rest
                .strip_prefix("tags/block/")
                .or_else(|| rest.strip_prefix("tags/blocks/"))
                .and_then(|t| t.strip_suffix(".json"))
            else {
                continue;
            };
            let Some(bytes) = first.read(&name)? else { continue };
            let json =
                json::parse(&bytes).map_err(|reason| AssetError::Asset { path: name.clone(), reason })?;
            let values = json
                .get("values")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| v.as_str().or_else(|| v.get("id").and_then(Json::as_str)))
                .map(|v| match v.strip_prefix('#') {
                    Some(t) => format!("#{}", resource(t)),
                    None => resource(v),
                })
                .collect();
            tags.insert(format!("{ns}:{tag}"), values);
        }
        fn members(
            tag: &str,
            tags: &BTreeMap<String, Vec<String>>,
            seen: &mut BTreeSet<String>,
            out: &mut BTreeSet<String>,
        ) {
            if !seen.insert(tag.to_owned()) {
                return;
            }
            for v in tags.get(tag).map(Vec::as_slice).unwrap_or(&[]) {
                match v.strip_prefix('#') {
                    Some(inner) => members(inner, tags, seen, out),
                    None => {
                        out.insert(v.clone());
                    }
                }
            }
        }
        let mut by_block: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for tag in tags.keys() {
            let mut blocks = BTreeSet::new();
            members(tag, &tags, &mut BTreeSet::new(), &mut blocks);
            for block in blocks {
                by_block.entry(block).or_default().push(tag.clone());
            }
        }
        Ok(by_block)
    }

    /// The state that stands for a block in a palette: its block state
    /// file's first variant, or the block alone where the file is made of
    /// parts (fences, walls), which draws its post.
    pub fn icon_state(&self, id: &str) -> Result<BlockState, AssetError> {
        let mut state = BlockState::new(id);
        if let Some(file) = self.block_state_file(id)?
            && let Some((key, _)) = file.get("variants").and_then(Json::as_object).and_then(|v| v.first())
        {
            for pair in key.split(',').filter(|c| !c.is_empty() && *c != "normal") {
                if let Some((k, v)) = pair.split_once('=') {
                    state.properties.push((k.to_owned(), v.to_owned()));
                }
            }
        }
        Ok(state)
    }

    /// The texture layer of the particle texture of a state's first model,
    /// for blocks the game draws without model faces (chests, signs, beds).
    /// Only a layer loaded already is returned, so the texture array a
    /// caller holds stays complete.
    pub fn particle_layer(&self, state: &BlockState) -> Result<Option<u32>, AssetError> {
        let Some(file) = self.block_state_file(&state.name)? else { return Ok(None) };
        let first_model = |v: &Json| {
            let v = v.as_array().and_then(|a| a.first()).unwrap_or(v);
            v.get("model").and_then(Json::as_str).map(str::to_owned)
        };
        let model_id = match file.get("variants").and_then(Json::as_object) {
            Some(variants) => variants
                .iter()
                .find(|(key, _)| matches_variant(key, state))
                .or_else(|| variants.first())
                .and_then(|(_, v)| first_model(v)),
            None => file
                .get("multipart")
                .and_then(Json::as_array)
                .and_then(|parts| parts.iter().find_map(|p| p.get("apply").and_then(first_model))),
        };
        let Some(model) = model_id.map(|id| self.model(&id)).transpose()?.flatten() else { return Ok(None) };
        let Some(sprite) = model::resolve_texture(&model.textures, "#particle") else { return Ok(None) };
        Ok(self.lock().texture_ids.get(&sprite.id).copied())
    }

    /// The texture layer of a texture id such as `minecraft:block/water_still`,
    /// loading it if needed; layer 0 when it is missing.
    pub fn texture_layer(&self, id: &str) -> Result<u32, AssetError> {
        Ok(self.texture(&resource(id), &mut Vec::new())?.0)
    }

    /// Loads every texture any block state of these assets can use, so the
    /// texture array is complete before meshing starts. Returns the number
    /// of layers.
    pub fn preload_block_textures(&self) -> Result<usize, AssetError> {
        let mut names: Vec<String> = Vec::new();
        for archive in &self.archives {
            for n in archive.names() {
                if let Some((ns, rest)) =
                    n.strip_prefix("assets/").and_then(|r| r.split_once("/blockstates/"))
                    && let Some(block) = rest.strip_suffix(".json")
                {
                    names.push(format!("{ns}:{block}"));
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        let mut models = std::collections::BTreeSet::new();
        for name in &names {
            let Some(file) = self.block_state_file(name)? else { continue };
            let mut collect = |v: &Json| {
                let items: Vec<&Json> = match v.as_array() {
                    Some(items) => items.iter().collect(),
                    None => vec![v],
                };
                for item in items {
                    if let Some(m) = item.get("model").and_then(Json::as_str) {
                        models.insert(resource(m));
                    }
                }
            };
            for (_, v) in file.get("variants").and_then(Json::as_object).unwrap_or(&[]) {
                collect(v);
            }
            for part in file.get("multipart").and_then(Json::as_array).unwrap_or(&[]) {
                if let Some(apply) = part.get("apply") {
                    collect(apply);
                }
            }
        }
        let mut problems = Vec::new();
        for id in &models {
            let Some(model) = self.model(id)? else { continue };
            for def in model.textures.values() {
                if !def.value.starts_with('#') {
                    self.texture(&resource(&def.value), &mut problems)?;
                }
            }
        }
        for fluid in ["minecraft:block/water_still", "minecraft:block/lava_still"] {
            self.texture(fluid, &mut problems)?;
        }
        Ok(self.lock().textures.len())
    }
}

impl TextureArray {
    /// Mipmap levels, the full size first, each holding every layer one after
    /// another. Colours are averaged weighted by alpha, so fully clear pixels
    /// do not darken the edges of leaves and glass.
    pub fn mip_levels(&self) -> Vec<Vec<u8>> {
        let mut levels = vec![self.layers.concat()];
        let mut size = self.size as usize;
        let mut current: Vec<Vec<u8>> = self.layers.clone();
        while size > 1 {
            let half = size / 2;
            current = current
                .iter()
                .map(|layer| {
                    let mut out = vec![0u8; half * half * 4];
                    for y in 0..half {
                        for x in 0..half {
                            let (mut rgb, mut alpha, mut weight) = ([0u32; 3], 0u32, 0u32);
                            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                                let i = ((y * 2 + dy) * size + x * 2 + dx) * 4;
                                let a = u32::from(layer[i + 3]);
                                for c in 0..3 {
                                    rgb[c] += u32::from(layer[i + c]) * a;
                                }
                                alpha += a;
                                weight += a;
                            }
                            let o = (y * half + x) * 4;
                            for c in 0..3 {
                                out[o + c] = rgb[c].checked_div(weight).map_or(0, |v| v as u8);
                            }
                            out[o + 3] = (alpha / 4) as u8;
                        }
                    }
                    out
                })
                .collect();
            size = half;
            levels.push(current.concat());
        }
        levels
    }
}
