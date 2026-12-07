//! Block states, block models and baking them into quads, following the
//! game's rules: model parents and texture references, element rotation with
//! rescaling, block state rotations, uvlock, variants and multipart.

// Model files store numbers as JSON doubles; they become f32 positions and
// small integer angles, rotations and tint indices.
#![allow(clippy::cast_possible_truncation)]

use std::collections::BTreeMap;

use crate::json::Json;

/// A face direction. Order: down, up, north, south, west, east.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Dir {
    pub const ALL: [Dir; 6] = [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East];

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "down" | "bottom" => Self::Down,
            "up" | "top" => Self::Up,
            "north" => Self::North,
            "south" => Self::South,
            "west" => Self::West,
            "east" => Self::East,
            _ => return None,
        })
    }

    pub fn normal(self) -> [f32; 3] {
        match self {
            Self::Down => [0.0, -1.0, 0.0],
            Self::Up => [0.0, 1.0, 0.0],
            Self::North => [0.0, 0.0, -1.0],
            Self::South => [0.0, 0.0, 1.0],
            Self::West => [-1.0, 0.0, 0.0],
            Self::East => [1.0, 0.0, 0.0],
        }
    }

    /// The direction a normal points in, when it is axis-aligned.
    pub fn from_normal(n: [f32; 3]) -> Option<Self> {
        Self::ALL.into_iter().find(|d| {
            let m = d.normal();
            (n[0] - m[0]).abs() < 1e-4 && (n[1] - m[1]).abs() < 1e-4 && (n[2] - m[2]).abs() < 1e-4
        })
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// `minecraft:block/stone` from `block/stone`, `stone` or `minecraft:block/stone`.
pub fn resource(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// The archive path of a resource: `assets/<namespace>/<kind>/<path><ext>`.
pub fn resource_path(id: &str, kind: &str, ext: &str) -> String {
    let id = resource(id);
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
    format!("assets/{ns}/{kind}/{path}{ext}")
}

#[derive(Clone, Debug)]
pub struct FaceDef {
    pub uv: Option<[f32; 4]>,
    pub texture: String,
    pub cullface: Option<Dir>,
    pub rotation: u32,
    pub tint: i32,
}

#[derive(Clone, Debug)]
pub struct Rotation {
    pub origin: [f32; 3],
    /// The rotation as a matrix: one axis and angle, or since 26.1 angles
    /// about x, y and z applied as X·Y·Z.
    matrix: M3,
    /// For one-axis rotations with `rescale`: that axis and the factor that
    /// stretches the other two back to the block's size.
    rescale: Option<(usize, f32)>,
}

#[derive(Clone, Debug)]
pub struct Element {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<Rotation>,
    pub shade: bool,
    /// Since 26.1: shade the element as if it faced this way, as plants do.
    pub shade_dir: Option<Dir>,
    /// Since 26.1: light the element emits, 0 to 15.
    pub light: u8,
    pub faces: Vec<(Dir, FaceDef)>,
}

/// A model's texture variable: a sprite id or a reference to another
/// variable. Since 26.1 a definition can also force the translucent pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureDef {
    pub value: String,
    pub force_translucent: bool,
}

/// A resolved texture: its sprite id and whether it must render translucent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub id: String,
    pub force_translucent: bool,
}

/// A model with its parents merged.
#[derive(Clone, Debug, Default)]
pub struct Model {
    /// Ordered, so everything that walks them, such as loading textures into
    /// layers, does so the same way on every run.
    pub textures: BTreeMap<String, TextureDef>,
    pub elements: Vec<Element>,
    pub ambient_occlusion: bool,
}

fn floats<const N: usize>(json: Option<&Json>) -> Option<[f32; N]> {
    let items = json?.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64()? as f32;
    }
    Some(out)
}

pub(crate) fn parse_elements(json: &Json) -> Result<Vec<Element>, String> {
    let items = json.as_array().ok_or("elements is not a list")?;
    items
        .iter()
        .map(|e| {
            let from = floats::<3>(e.get("from")).ok_or("element without from")?;
            let to = floats::<3>(e.get("to")).ok_or("element without to")?;
            let rotation = match e.get("rotation") {
                None => None,
                Some(r) => {
                    let origin = floats::<3>(r.get("origin")).unwrap_or([8.0; 3]);
                    let angle_of = |k: &str| r.get(k).and_then(Json::as_f64).unwrap_or(0.0) as f32;
                    let axis = match r.get("axis").and_then(Json::as_str) {
                        Some("x") => Some(0),
                        Some("y") => Some(1),
                        Some("z") => Some(2),
                        Some(other) => return Err(format!("unknown rotation axis {other}")),
                        None => None,
                    };
                    match axis {
                        Some(axis) => {
                            let angle = angle_of("angle");
                            let rescale =
                                r.get("rescale").and_then(Json::as_bool).unwrap_or(false) && angle != 0.0;
                            Some(Rotation {
                                origin,
                                matrix: rot_axis(axis, angle),
                                rescale: rescale.then(|| (axis, 1.0 / angle.to_radians().cos())),
                            })
                        }
                        None => {
                            let m = mat_mul(
                                &mat_mul(&rot_axis(0, angle_of("x")), &rot_axis(1, angle_of("y"))),
                                &rot_axis(2, angle_of("z")),
                            );
                            Some(Rotation { origin, matrix: m, rescale: None })
                        }
                    }
                }
            };
            let mut faces = Vec::new();
            for (name, face) in e.get("faces").and_then(Json::as_object).unwrap_or(&[]) {
                let dir = Dir::parse(name).ok_or_else(|| format!("unknown face {name}"))?;
                faces.push((
                    dir,
                    FaceDef {
                        uv: floats::<4>(face.get("uv")),
                        texture: face.get("texture").and_then(Json::as_str).unwrap_or("#missing").to_owned(),
                        cullface: face.get("cullface").and_then(Json::as_str).and_then(Dir::parse),
                        rotation: face
                            .get("rotation")
                            .and_then(Json::as_f64)
                            .map_or(0, |r| (r as i64).rem_euclid(360) as u32),
                        tint: face.get("tintindex").and_then(Json::as_f64).map_or(-1, |t| t as i32),
                    },
                ));
            }
            Ok(Element {
                from,
                to,
                rotation,
                shade: e.get("shade").and_then(Json::as_bool).unwrap_or(true),
                shade_dir: e.get("shade_direction_override").and_then(Json::as_str).and_then(Dir::parse),
                light: e.get("light_emission").and_then(Json::as_f64).map_or(0, |l| l.clamp(0.0, 15.0) as u8),
                faces,
            })
        })
        .collect()
}

/// Follows `#name` references to a sprite, or `None` when one is missing.
/// Forcing translucency anywhere along the chain applies to the sprite.
pub fn resolve_texture(textures: &BTreeMap<String, TextureDef>, reference: &str) -> Option<Sprite> {
    let mut current = reference.to_owned();
    let mut force_translucent = false;
    for _ in 0..32 {
        match current.strip_prefix('#') {
            Some(name) => {
                let def = textures.get(name)?;
                force_translucent |= def.force_translucent;
                current = def.value.clone();
            }
            None => return Some(Sprite { id: resource(&current), force_translucent }),
        }
    }
    None
}

/// The texture used where a model refers to one it does not define.
pub const MISSING_TEXTURE: &str = "cubit:missing";

/// A quad ready to mesh, in block space (0 to 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub positions: [[f32; 3]; 4],
    /// Texture coordinates in 0 to 1, per vertex.
    pub uvs: [[f32; 2]; 4],
    /// The texture's id, such as `minecraft:block/stone`.
    pub texture: String,
    pub force_translucent: bool,
    /// The direction its shading follows; its own direction unless overridden.
    pub shade_dir: Option<Dir>,
    /// Light it emits, 0 to 15.
    pub light: u8,
    /// The face's direction after rotation, when it is axis-aligned.
    pub dir: Option<Dir>,
    pub normal: [f32; 3],
    /// The neighbour that hides this face when it is opaque.
    pub cullface: Option<Dir>,
    /// Which biome colour tints it, or -1.
    pub tint: i32,
    pub shade: bool,
}

type M3 = [[f32; 3]; 3];

fn rot_axis(axis: usize, degrees: f32) -> M3 {
    let (s, c) = degrees.to_radians().sin_cos();
    // Snap tiny values so quarter turns stay exact.
    let snap = |v: f32| if v.abs() < 1e-6 { 0.0 } else { v };
    let (s, c) = (snap(s), snap(c));
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        1 => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

fn mul(m: &M3, v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn mat_mul(a: &M3, b: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// The default texture area of a face, from the element's box (in 0 to 16).
fn default_uv(dir: Dir, from: [f32; 3], to: [f32; 3]) -> [f32; 4] {
    match dir {
        Dir::Down => [from[0], 16.0 - to[2], to[0], 16.0 - from[2]],
        Dir::Up => [from[0], from[2], to[0], to[2]],
        Dir::North => [16.0 - to[0], 16.0 - to[1], 16.0 - from[0], 16.0 - from[1]],
        Dir::South => [from[0], 16.0 - to[1], to[0], 16.0 - from[1]],
        Dir::West => [from[2], 16.0 - to[1], to[2], 16.0 - from[1]],
        Dir::East => [16.0 - to[2], 16.0 - to[1], 16.0 - from[2], 16.0 - from[1]],
    }
}

/// The face's corners in the game's vertex order (counter-clockwise from outside).
fn face_corners(dir: Dir, a: [f32; 3], b: [f32; 3]) -> [[f32; 3]; 4] {
    let ([x0, y0, z0], [x1, y1, z1]) = (a, b);
    match dir {
        Dir::Down => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
        Dir::Up => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        Dir::North => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        Dir::South => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        Dir::West => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        Dir::East => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
    }
}

/// UV per vertex: corner `i` takes u from (0, 0, 2, 2) and v from (1, 3, 3, 1)
/// of the uv rectangle, shifted by the face's rotation.
fn corner_uvs(uv: [f32; 4], rotation: u32) -> [[f32; 2]; 4] {
    let shift = (rotation / 90) as usize;
    std::array::from_fn(|i| {
        let k = (i + shift) % 4;
        let u = if k == 0 || k == 1 { uv[0] } else { uv[2] };
        let v = if k == 0 || k == 3 { uv[1] } else { uv[3] };
        [u / 16.0, v / 16.0]
    })
}

/// A block state's rotation of a whole model, as in the game: by -x about
/// the X axis, then -y about the Y axis, around the block's centre.
pub struct ModelTransform {
    matrix: M3,
    pub uvlock: bool,
    pub identity: bool,
}

impl ModelTransform {
    pub fn new(x: i32, y: i32, uvlock: bool) -> Self {
        let rx = rot_axis(0, -(x as f32));
        let ry = rot_axis(1, -(y as f32));
        Self { matrix: mat_mul(&ry, &rx), uvlock, identity: x.rem_euclid(360) == 0 && y.rem_euclid(360) == 0 }
    }

    fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let q = mul(&self.matrix, [p[0] - 0.5, p[1] - 0.5, p[2] - 0.5]);
        [q[0] + 0.5, q[1] + 0.5, q[2] + 0.5]
    }

    fn apply_dir(&self, d: Dir) -> Dir {
        Dir::from_normal(mul(&self.matrix, d.normal())).unwrap_or(d)
    }
}

/// The box around each element with at least one face, in block units after
/// the element's rotation and the variant's: what the block is picked by.
/// Flat elements, such as rails, get a sixteenth of a block of thickness, as
/// the game's outlines have.
pub fn element_boxes(model: &Model, transform: &ModelTransform) -> Vec<[[f32; 3]; 2]> {
    const MIN: f32 = 1.0 / 16.0;
    let mut out = Vec::new();
    for element in model.elements.iter().filter(|e| !e.faces.is_empty()) {
        let from = element.from.map(|v| v / 16.0);
        let to = element.to.map(|v| v / 16.0);
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for corner in 0..8 {
            let mut p = [0, 1, 2].map(|a| if corner >> a & 1 == 0 { from[a] } else { to[a] });
            if let Some(r) = &element.rotation {
                let origin = r.origin.map(|v| v / 16.0);
                let mut v = mul(&r.matrix, [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]]);
                if let Some((axis, scale)) = r.rescale {
                    for (a, c) in v.iter_mut().enumerate() {
                        if a != axis {
                            *c *= scale;
                        }
                    }
                }
                p = [v[0] + origin[0], v[1] + origin[1], v[2] + origin[2]];
            }
            let p = transform.apply(p);
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        for a in 0..3 {
            if hi[a] - lo[a] < MIN {
                let mid = f32::midpoint(lo[a], hi[a]).clamp(MIN / 2.0, 1.0 - MIN / 2.0);
                lo[a] = mid - MIN / 2.0;
                hi[a] = mid + MIN / 2.0;
            }
        }
        out.push([lo, hi]);
    }
    out
}

/// Bakes a merged model's elements into quads. A face whose texture is not
/// defined gets the missing texture, and the problem is added to `problems`.
pub fn bake(model: &Model, transform: &ModelTransform, problems: &mut Vec<String>) -> Vec<Quad> {
    let mut quads = Vec::new();
    for element in &model.elements {
        let from = element.from.map(|v| v / 16.0);
        let to = element.to.map(|v| v / 16.0);
        for (dir, face) in &element.faces {
            // A face's texture is always a reference into the model's textures; newer
            // models write it without the leading #.
            let reference = if face.texture.starts_with('#') {
                face.texture.clone()
            } else {
                format!("#{}", face.texture)
            };
            let sprite = resolve_texture(&model.textures, &reference).unwrap_or_else(|| {
                problems.push(format!("texture {} is not defined", face.texture));
                Sprite { id: MISSING_TEXTURE.to_owned(), force_translucent: false }
            });
            let mut positions = face_corners(*dir, from, to);
            // Element rotation, with optional rescale of the two other axes.
            let mut normal = dir.normal();
            let mut shade_normal = element.shade_dir.unwrap_or(*dir).normal();
            if let Some(r) = &element.rotation {
                let origin = r.origin.map(|v| v / 16.0);
                for p in &mut positions {
                    let mut v = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
                    v = mul(&r.matrix, v);
                    if let Some((axis, scale)) = r.rescale {
                        for (a, c) in v.iter_mut().enumerate() {
                            if a != axis {
                                *c *= scale;
                            }
                        }
                    }
                    *p = [v[0] + origin[0], v[1] + origin[1], v[2] + origin[2]];
                }
                normal = mul(&r.matrix, normal);
                if element.shade_dir.is_none() {
                    shade_normal = normal;
                }
            }
            let world_positions = positions.map(|p| transform.apply(p));
            let world_normal = mul(&transform.matrix, normal);
            let world_dir = Dir::from_normal(world_normal);
            let uvs = if transform.uvlock && !transform.identity && world_dir.is_some() {
                // Texture stays aligned to the world: map the rotated face as if it were unrotated.
                let d = world_dir.unwrap_or(*dir);
                let lo = [0, 1, 2]
                    .map(|i| world_positions.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min) * 16.0);
                let hi = [0, 1, 2]
                    .map(|i| world_positions.iter().map(|p| p[i]).fold(f32::NEG_INFINITY, f32::max) * 16.0);
                let uv = default_uv(d, lo, hi);
                // Re-derive the corner order for the rotated face, then match each vertex to its corner.
                let corners = face_corners(d, lo.map(|v| v / 16.0), hi.map(|v| v / 16.0));
                let corner_uv = corner_uvs(uv, face.rotation);
                std::array::from_fn(|i| {
                    let p = world_positions[i];
                    let nearest = (0..4)
                        .min_by(|&a, &b| {
                            let da: f32 = (0..3).map(|k| (corners[a][k] - p[k]).powi(2)).sum();
                            let db: f32 = (0..3).map(|k| (corners[b][k] - p[k]).powi(2)).sum();
                            da.total_cmp(&db)
                        })
                        .unwrap_or(i);
                    corner_uv[nearest]
                })
            } else {
                corner_uvs(
                    face.uv.unwrap_or_else(|| default_uv(*dir, element.from, element.to)),
                    face.rotation,
                )
            };
            let shade_dir = Dir::from_normal(mul(&transform.matrix, shade_normal));
            quads.push(Quad {
                positions: world_positions,
                uvs,
                texture: sprite.id,
                force_translucent: sprite.force_translucent,
                shade_dir,
                light: element.light,
                dir: world_dir,
                normal: world_normal,
                cullface: face.cullface.map(|c| transform.apply_dir(c)),
                tint: face.tint,
                shade: element.shade,
            });
        }
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn y_rotation_turns_north_to_east() {
        let t = ModelTransform::new(0, 90, false);
        assert_eq!(t.apply_dir(Dir::North), Dir::East);
        assert_eq!(t.apply_dir(Dir::East), Dir::South);
        let t = ModelTransform::new(90, 0, false);
        assert_eq!(t.apply_dir(Dir::Up), Dir::North);
    }

    #[test]
    fn a_full_cube_bakes_to_the_unit_box() {
        let mut model = Model { ambient_occlusion: true, ..Model::default() };
        model
            .textures
            .insert("all".into(), TextureDef { value: "block/stone".into(), force_translucent: false });
        model.elements.push(Element {
            from: [0.0; 3],
            to: [16.0; 3],
            rotation: None,
            shade: true,
            shade_dir: None,
            light: 0,
            faces: Dir::ALL
                .iter()
                .map(|&d| {
                    (
                        d,
                        FaceDef {
                            uv: None,
                            texture: "#all".into(),
                            cullface: Some(d),
                            rotation: 0,
                            tint: -1,
                        },
                    )
                })
                .collect(),
        });
        let mut problems = Vec::new();
        let quads = bake(&model, &ModelTransform::new(0, 0, false), &mut problems);
        assert!(problems.is_empty());
        assert_eq!(quads.len(), 6);
        let up = quads.iter().find(|q| q.dir == Some(Dir::Up)).unwrap();
        assert_eq!(up.positions, [[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]]);
        assert_eq!(up.uvs, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        assert_eq!(up.texture, "minecraft:block/stone");
    }
}
