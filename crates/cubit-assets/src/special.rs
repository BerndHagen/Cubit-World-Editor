//! Inventory pictures of the items the game draws with a shape of its own
//! code instead of a model file: the shield, chests, beds, shulker boxes,
//! heads, banners, the conduit, the decorated pot and the copper golem's
//! statue. Their textures and how
//! the inventory tilts them are in the game's files; the shapes are written
//! down here, as boxes with the place of their texture.
//!
//! A shape is in sixteenths of a block, as the game's own: a box's texture
//! is unfolded from its corner `uv` the way every entity's is.

use cubit_json::Json;

use crate::png::{self, Image};
use crate::{AssetError, Assets};

/// Width and height of a picture, in pixels: an inventory slot's 16 pixels, four times as large.
pub const PICTURE: u32 = 64;
/// How many times finer it is drawn before it is made small, for smooth edges.
const FINE: u32 = 4;

/// A box of a shape.
#[derive(Clone, Copy)]
struct Cuboid {
    uv: [f32; 2],
    min: [f32; 3],
    size: [f32; 3],
    /// Grown by this on every side, its texture kept.
    grow: f32,
    /// Which of the shape's textures it shows.
    texture: usize,
}

const fn cuboid(uv: [f32; 2], min: [f32; 3], size: [f32; 3]) -> Cuboid {
    Cuboid { uv, min, size, grow: 0.0, texture: 0 }
}

/// Boxes that move together: turned (about z, then y, then x, in radians) and put at `at`.
struct Part {
    at: [f32; 3],
    turn: [f32; 3],
    boxes: Vec<Cuboid>,
}

fn part(at: [f32; 3], boxes: Vec<Cuboid>) -> Part {
    Part { at, turn: [0.0; 3], boxes }
}

/// Where a shape's own space lies in the block: scaled, then moved, in blocks.
#[derive(Clone, Copy)]
struct Place {
    scale: [f32; 3],
    then: [f32; 3],
}

struct Shape {
    parts: Vec<Part>,
    /// Faces given one by one, with the texture each shows: those of a block's model.
    faces: Vec<(usize, Face)>,
    place: Place,
    /// Each with how wide it is in the game's own files; a resource pack's may be finer.
    textures: Vec<(Image, f32)>,
    /// Lit evenly, as an item held before the viewer; else from above, as a block.
    front_lit: bool,
    /// Models whose inventory tilt it has, the first that gives one.
    tilt_of: Vec<String>,
}

/// Linear algebra on three rows of a turn and scale.
type Turn = [[f32; 3]; 3];

fn times(a: &Turn, b: &Turn) -> Turn {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    out
}

fn apply(m: &Turn, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

fn about_x(a: f32) -> Turn {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn about_y(a: f32) -> Turn {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn about_z(a: f32) -> Turn {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// How the inventory shows a model: turned, scaled and moved (in blocks).
struct Tilt {
    turn: Turn,
    scale: [f32; 3],
    by: [f32; 3],
}

const COLORS: [(&str, [f32; 3]); 16] = [
    ("white", [249.0, 255.0, 254.0]),
    ("orange", [249.0, 128.0, 29.0]),
    ("magenta", [199.0, 78.0, 189.0]),
    ("light_blue", [58.0, 179.0, 218.0]),
    ("yellow", [254.0, 216.0, 61.0]),
    ("lime", [128.0, 199.0, 31.0]),
    ("pink", [243.0, 139.0, 170.0]),
    ("gray", [71.0, 79.0, 82.0]),
    ("light_gray", [157.0, 157.0, 151.0]),
    ("cyan", [22.0, 156.0, 156.0]),
    ("purple", [137.0, 50.0, 184.0]),
    ("blue", [60.0, 68.0, 170.0]),
    ("brown", [131.0, 84.0, 50.0]),
    ("green", [94.0, 124.0, 22.0]),
    ("red", [176.0, 46.0, 38.0]),
    ("black", [29.0, 29.0, 33.0]),
];

impl Assets {
    /// The inventory picture of an item or block the game draws with a shape
    /// of its own code, `PICTURE` pixels wide and high; `None` for any other,
    /// and where these game files lack its texture.
    pub fn special_picture(&self, id: &str) -> Result<Option<Image>, AssetError> {
        // A head or banner on a wall is the same item.
        let name = id.strip_prefix("minecraft:").unwrap_or(id).replace("wall_", "");
        let Some(shape) = self.shape(&name)? else { return Ok(None) };
        for model in &shape.tilt_of {
            if let Some(tilt) = self.inventory_tilt(model)? {
                return Ok(Some(draw(&shape, &tilt)));
            }
        }
        Ok(None)
    }

    /// The first of these textures of `entity/` the game files have.
    fn entity_texture(&self, names: &[&str]) -> Result<Option<Image>, AssetError> {
        for name in names {
            let path = format!("assets/minecraft/textures/entity/{name}.png");
            if let Some(bytes) = self.read(&path)? {
                return png::decode(&bytes).map(Some).map_err(|reason| AssetError::Asset { path, reason });
            }
        }
        Ok(None)
    }

    /// The inventory's `display` of a model, its own or the nearest parent's.
    fn inventory_tilt(&self, model: &str) -> Result<Option<Tilt>, AssetError> {
        let mut next = model.to_owned();
        for _ in 0..8 {
            let bare = next.strip_prefix("minecraft:").unwrap_or(&next);
            let Some(doc) = self.json(&format!("assets/minecraft/models/{bare}.json"))? else {
                return Ok(None);
            };
            if let Some(gui) = doc.get("display").and_then(|d| d.get("gui")) {
                let three = |key: &str, or: f32| {
                    let list = gui.get(key).and_then(Json::as_array);
                    #[allow(clippy::cast_possible_truncation)]
                    [0, 1, 2]
                        .map(|i| list.and_then(|l| l.get(i)).and_then(Json::as_f64).map_or(or, |v| v as f32))
                };
                let [x, y, z] = three("rotation", 0.0).map(f32::to_radians);
                return Ok(Some(Tilt {
                    turn: times(&times(&about_x(x), &about_y(y)), &about_z(z)),
                    scale: three("scale", 1.0),
                    by: three("translation", 0.0).map(|v| v / 16.0),
                }));
            }
            let Some(parent) = doc.get("parent").and_then(Json::as_str) else { return Ok(None) };
            next = parent.to_owned();
        }
        Ok(None)
    }

    fn shape(&self, name: &str) -> Result<Option<Shape>, AssetError> {
        let name = name.strip_prefix("waxed_").unwrap_or(name);
        let own = format!("item/{name}");
        if name == "shield" {
            let texture = ["shield/shield_base_nopattern", "shield_base_nopattern"];
            let Some(texture) = self.entity_texture(&texture)? else { return Ok(None) };
            return Ok(Some(Shape {
                parts: vec![part(
                    [0.0; 3],
                    vec![
                        cuboid([0.0, 0.0], [-6.0, -11.0, -2.0], [12.0, 22.0, 1.0]),
                        cuboid([26.0, 0.0], [-1.0, -3.0, -1.0], [2.0, 6.0, 6.0]),
                    ],
                )],
                faces: Vec::new(),
                place: Place { scale: [1.0, -1.0, -1.0], then: [0.0; 3] },
                textures: vec![(texture, 64.0)],
                front_lit: true,
                tilt_of: vec![own],
            }));
        }
        if let Some(kind) = name.strip_suffix("chest") {
            let file = match kind {
                "" => "normal".to_owned(),
                "trapped_" => "trapped".to_owned(),
                "ender_" => "ender".to_owned(),
                copper if copper.ends_with("copper_") => {
                    let age = copper.trim_end_matches("copper_").trim_end_matches('_');
                    if age.is_empty() { "copper".to_owned() } else { format!("copper_{age}") }
                }
                _ => return Ok(None),
            };
            let Some(texture) = self.entity_texture(&[&format!("chest/{file}")])? else { return Ok(None) };
            return Ok(Some(self.chest(texture, own)));
        }
        if let Some(color) = name.strip_suffix("_bed") {
            let Some(texture) = self.entity_texture(&[&format!("bed/{color}")])? else {
                return self.model_bed(color);
            };
            return Ok(Some(bed(texture, own)));
        }
        if let Some(color) = name.strip_suffix("shulker_box") {
            let color = color.trim_end_matches('_');
            let file = if color.is_empty() {
                "shulker/shulker".to_owned()
            } else {
                format!("shulker/shulker_{color}")
            };
            let Some(texture) = self.entity_texture(&[&file])? else { return Ok(None) };
            return Ok(Some(Shape {
                parts: vec![part(
                    [0.0, 24.0, 0.0],
                    vec![
                        cuboid([0.0, 28.0], [-8.0, -8.0, -8.0], [16.0, 8.0, 16.0]),
                        cuboid([0.0, 0.0], [-8.0, -16.0, -8.0], [16.0, 12.0, 16.0]),
                    ],
                )],
                faces: Vec::new(),
                place: Place { scale: [1.0, -1.0, -1.0], then: [0.5, 1.5, 0.5] },
                textures: vec![(texture, 64.0)],
                front_lit: false,
                tilt_of: vec![own, "item/template_shulker_box".to_owned()],
            }));
        }
        if let Some(color) = name.strip_suffix("_banner") {
            let Some(&(_, rgb)) = COLORS.iter().find(|(n, _)| *n == color) else { return Ok(None) };
            let Some(wood) = self.entity_texture(&["banner/banner_base", "banner_base"])? else {
                return Ok(None);
            };
            let Some(mask) = self.entity_texture(&["banner/base"])? else { return Ok(None) };
            return Ok(Some(banner(wood, &mask, rgb, own)));
        }
        if name == "conduit" {
            let Some(texture) = self.entity_texture(&["conduit/base"])? else { return Ok(None) };
            return Ok(Some(Shape {
                parts: vec![part([0.0; 3], vec![cuboid([0.0, 0.0], [-3.0; 3], [6.0; 3])])],
                faces: Vec::new(),
                place: Place { scale: [1.0; 3], then: [0.5; 3] },
                textures: vec![(texture, 32.0)],
                front_lit: false,
                tilt_of: vec![own],
            }));
        }
        if let Some(age) = name.strip_suffix("copper_golem_statue") {
            let files = [
                format!("copper_golem/{age}copper_golem"),
                format!("copper_golem/copper_golem_{}", age.trim_end_matches('_')),
            ];
            let Some(texture) = self.entity_texture(&files.each_ref().map(String::as_str))? else {
                return Ok(None);
            };
            return Ok(Some(golem(texture, own)));
        }
        if name == "decorated_pot" {
            let Some(base) = self.entity_texture(&["decorated_pot/decorated_pot_base"])? else {
                return Ok(None);
            };
            let Some(side) = self.entity_texture(&["decorated_pot/decorated_pot_side"])? else {
                return Ok(None);
            };
            return Ok(Some(pot(base, side, own)));
        }
        self.head(name, own)
    }

    /// A bed as 26.1 on draws it, from its two block models: the head, and
    /// the foot a block behind it.
    fn model_bed(&self, color: &str) -> Result<Option<Shape>, AssetError> {
        let mut faces = Vec::new();
        let mut textures = Vec::new();
        for (half, behind) in [("head", 0.0), ("foot", 16.0)] {
            let state: cubit_chunk::BlockState =
                match format!("minecraft:{color}_bed[facing=north,occupied=false,part={half}]").parse() {
                    Ok(state) => state,
                    Err(_) => return Ok(None),
                };
            let baked = self.bake(&state)?;
            for q in baked.parts.iter().filter_map(|g| g.first()).flat_map(|a| &a.quads) {
                let image = self.lock().textures.get(q.texture as usize).map(|(_, i, _)| i.clone());
                let Some(image) = image else { continue };
                textures.push((image, 16.0));
                faces.push((
                    textures.len() - 1,
                    (
                        q.positions.map(|p| [p[0] * 16.0, p[1] * 16.0, p[2] * 16.0 + behind]),
                        q.uvs.map(|uv| uv.map(|v| v * 16.0)),
                    ),
                ));
            }
        }
        if faces.is_empty() {
            return Ok(None);
        }
        Ok(Some(Shape {
            parts: Vec::new(),
            faces,
            place: Place { scale: [1.0; 3], then: [0.0; 3] },
            textures,
            front_lit: false,
            tilt_of: vec![format!("block/{color}_bed_head")],
        }))
    }

    /// Since 1.15 a chest's texture lies the right way up for a shape that
    /// does; before, the shape hung upside down and was turned over.
    fn chest(&self, texture: Image, own: String) -> Shape {
        let upright = self.read("assets/minecraft/textures/entity/bee/bee.png").is_ok_and(|b| b.is_some());
        let tilt_of = vec![own, "item/template_chest".to_owned(), "item/chest".to_owned()];
        if upright {
            let lid = vec![
                cuboid([0.0, 0.0], [1.0, 0.0, 0.0], [14.0, 5.0, 14.0]),
                cuboid([0.0, 0.0], [7.0, -2.0, 14.0], [2.0, 4.0, 1.0]),
            ];
            let body = cuboid([0.0, 19.0], [1.0, 0.0, 1.0], [14.0, 10.0, 14.0]);
            return Shape {
                parts: vec![part([0.0; 3], vec![body]), part([0.0, 9.0, 1.0], lid)],
                faces: Vec::new(),
                place: Place { scale: [1.0; 3], then: [0.0; 3] },
                textures: vec![(texture, 64.0)],
                front_lit: false,
                tilt_of,
            };
        }
        Shape {
            parts: vec![
                part([1.0, 6.0, 1.0], vec![cuboid([0.0, 19.0], [0.0; 3], [14.0, 10.0, 14.0])]),
                part([1.0, 7.0, 15.0], vec![cuboid([0.0, 0.0], [0.0, -5.0, -14.0], [14.0, 5.0, 14.0])]),
                part([8.0, 7.0, 15.0], vec![cuboid([0.0, 0.0], [-1.0, -2.0, -15.0], [2.0, 4.0, 1.0])]),
            ],
            faces: Vec::new(),
            place: Place { scale: [1.0, -1.0, -1.0], then: [0.0, 1.0, 1.0] },
            textures: vec![(texture, 64.0)],
            front_lit: false,
            tilt_of,
        }
    }

    fn head(&self, name: &str, own: String) -> Result<Option<Shape>, AssetError> {
        let (files, hat): (&[&str], bool) = match name {
            "skeleton_skull" => (&["skeleton/skeleton"], false),
            "wither_skeleton_skull" => (&["skeleton/wither_skeleton"], false),
            "zombie_head" => (&["zombie/zombie"], true),
            "creeper_head" => (&["creeper/creeper"], false),
            "player_head" => (&["player/wide/steve", "steve"], true),
            "piglin_head" => (&["piglin/piglin"], false),
            "dragon_head" => (&["enderdragon/dragon"], false),
            _ => return Ok(None),
        };
        let Some(texture) = self.entity_texture(files)? else { return Ok(None) };
        let half = std::f32::consts::PI;
        let about = |at, turn, boxes| Part { at, turn, boxes };
        // The head looks at the viewer: turned half round, as the item is.
        let mut parts = vec![];
        let mut scale = 1.0;
        let mut down = 0.0;
        match name {
            "piglin_head" => {
                let face = vec![
                    cuboid([0.0, 0.0], [-5.0, -8.0, -4.0], [10.0, 8.0, 8.0]),
                    cuboid([31.0, 1.0], [-2.0, -4.0, -5.0], [4.0, 4.0, 1.0]),
                    cuboid([2.0, 4.0], [2.0, -2.0, -5.0], [1.0, 2.0, 1.0]),
                    cuboid([2.0, 0.0], [-3.0, -2.0, -5.0], [1.0, 2.0, 1.0]),
                ];
                parts.push(about([0.0; 3], [0.0, half, 0.0], face));
                // The ears, where half a turn puts them: left and right change places.
                let ear = |uv, x: f32, out: f32| {
                    let lean = half / 6.0;
                    about(
                        [x, -6.0, 0.0],
                        [0.0, half, if x > 0.0 { -lean } else { lean }],
                        vec![cuboid(uv, [out, 0.0, -2.0], [1.0, 5.0, 4.0])],
                    )
                };
                parts.push(ear([51.0, 6.0], -4.5, 0.0));
                parts.push(ear([39.0, 6.0], 4.5, -1.0));
            }
            "dragon_head" => {
                scale = 0.75;
                down = -0.374_375;
                let mut skull = vec![
                    cuboid([176.0, 44.0], [-6.0, -1.0, -24.0], [12.0, 5.0, 16.0]),
                    cuboid([112.0, 30.0], [-8.0, -8.0, -10.0], [16.0; 3]),
                ];
                for x in [-5.0, 3.0] {
                    skull.push(cuboid([0.0, 0.0], [x, -12.0, -4.0], [2.0, 4.0, 6.0]));
                    skull.push(cuboid([112.0, 0.0], [x, -3.0, -22.0], [2.0, 2.0, 4.0]));
                }
                parts.push(about([0.0; 3], [0.0, half, 0.0], skull));
                let jaw = vec![cuboid([176.0, 65.0], [-6.0, 0.0, -16.0], [12.0, 4.0, 16.0])];
                parts.push(about([0.0, 4.0, 8.0], [0.2, half, 0.0], jaw));
            }
            _ => {
                let mut boxes = vec![cuboid([0.0, 0.0], [-4.0, -8.0, -4.0], [8.0; 3])];
                if hat {
                    boxes.push(Cuboid { grow: 0.25, ..cuboid([32.0, 0.0], [-4.0, -8.0, -4.0], [8.0; 3]) });
                }
                parts.push(about([0.0; 3], [0.0, half, 0.0], boxes));
            }
        }
        Ok(Some(Shape {
            parts,
            faces: Vec::new(),
            place: Place { scale: [-scale, -scale, scale], then: [0.5, -down, 0.5] },
            textures: vec![(texture, if name == "dragon_head" { 256.0 } else { 64.0 })],
            front_lit: false,
            tilt_of: vec![own, "item/template_skull".to_owned()],
        }))
    }
}

fn bed(texture: Image, own: String) -> Shape {
    let half = std::f32::consts::PI;
    let quarter = half / 2.0;
    // Lying: each half is a slab standing on end in the game's shape, 9 sixteenths up once laid down.
    // Head and foot side by side along z, the legs under the outer corners.
    let slab = |uv, z: f32| Part {
        at: [16.0, 9.0, z + 16.0],
        turn: [-quarter, 0.0, half],
        boxes: vec![cuboid(uv, [0.0; 3], [16.0, 16.0, 6.0])],
    };
    let leg = |uv, x: f32, z: f32| part([x, 0.0, z], vec![cuboid(uv, [0.0; 3], [3.0; 3])]);
    Shape {
        parts: vec![
            slab([0.0, 0.0], 0.0),
            slab([0.0, 22.0], -16.0),
            leg([50.0, 6.0], 0.0, 13.0),
            leg([50.0, 18.0], 13.0, 13.0),
            leg([50.0, 0.0], 0.0, -16.0),
            leg([50.0, 12.0], 13.0, -16.0),
        ],
        faces: Vec::new(),
        place: Place { scale: [1.0; 3], then: [0.0; 3] },
        textures: vec![(texture, 64.0)],
        front_lit: false,
        tilt_of: vec![own, "item/template_bed".to_owned()],
    }
}

fn banner(wood: Image, mask: &Image, rgb: [f32; 3], own: String) -> Shape {
    // The cloth: the pattern that covers all of it, in the banner's colour, over the plain texture.
    let mut cloth = wood.clone();
    if mask.width == wood.width && mask.height == wood.height {
        for (under, over) in cloth.rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask.rgba.as_chunks::<4>().0) {
            let a = f32::from(over[3]) / 255.0;
            for c in 0..3 {
                let dyed = f32::from(over[c]) * rgb[c] / 255.0;
                under[c] = byte(dyed * a + f32::from(under[c]) * (1.0 - a));
            }
            under[3] = under[3].max(over[3]);
        }
    }
    let flag = Cuboid { texture: 1, ..cuboid([0.0, 0.0], [-10.0, 0.0, -2.0], [20.0, 40.0, 1.0]) };
    let third = 2.0 / 3.0;
    Shape {
        parts: vec![
            part(
                [0.0; 3],
                vec![
                    cuboid([44.0, 0.0], [-1.0, -42.0, -1.0], [2.0, 42.0, 2.0]),
                    cuboid([0.0, 42.0], [-10.0, -44.0, -1.0], [20.0, 2.0, 2.0]),
                ],
            ),
            part([0.0, -44.0, 0.0], vec![flag]),
        ],
        faces: Vec::new(),
        place: Place { scale: [third, -third, -third], then: [0.5, 0.0, 0.5] },
        textures: vec![(wood, 64.0), (cloth, 64.0)],
        front_lit: true,
        tilt_of: vec![own, "item/template_banner".to_owned()],
    }
}

/// The copper golem as its statue stands by default.
fn golem(texture: Image, own: String) -> Shape {
    // The statue's shape is turned half round about z, its parts with it.
    let part = |at, boxes| Part { at, turn: [0.0, 0.0, std::f32::consts::PI], boxes };
    let grown = |by, b| Cuboid { grow: by, ..b };
    Shape {
        parts: vec![
            part([0.0, 5.0, 0.0], vec![cuboid([0.0, 15.0], [-4.0, -6.0, -3.0], [8.0, 6.0, 6.0])]),
            part(
                [0.0, 11.0, 0.0],
                vec![
                    grown(0.015, cuboid([0.0, 0.0], [-4.0, -5.0, -5.0], [8.0, 5.0, 10.0])),
                    cuboid([56.0, 0.0], [-1.0, -2.0, -6.0], [2.0, 3.0, 2.0]),
                    grown(-0.015, cuboid([37.0, 8.0], [-1.0, -9.0, -1.0], [2.0, 4.0, 2.0])),
                    grown(-0.015, cuboid([37.0, 0.0], [-2.0, -13.0, -2.0], [4.0; 3])),
                ],
            ),
            part([4.0, 11.0, 0.0], vec![cuboid([36.0, 16.0], [-3.0, -1.0, -2.0], [3.0, 10.0, 4.0])]),
            part([-4.0, 11.0, 0.0], vec![cuboid([50.0, 16.0], [0.0, -1.0, -2.0], [3.0, 10.0, 4.0])]),
            part(
                [0.0, 5.0, 0.0],
                vec![
                    cuboid([0.0, 27.0], [-4.0, 0.0, -2.0], [4.0, 5.0, 4.0]),
                    cuboid([16.0, 27.0], [0.0, 0.0, -2.0], [4.0, 5.0, 4.0]),
                ],
            ),
        ],
        faces: Vec::new(),
        place: Place { scale: [1.0, -1.0, -1.0], then: [0.5, 1.5, 0.5] },
        textures: vec![(texture, 64.0)],
        front_lit: false,
        tilt_of: vec![own, "item/template_copper_golem_statue".to_owned()],
    }
}

fn pot(base: Image, side: Image, own: String) -> Shape {
    let half = std::f32::consts::PI;
    let quarter = half / 2.0;
    let neck = vec![
        Cuboid { grow: -0.1, ..cuboid([0.0, 0.0], [4.0, 17.0, 4.0], [8.0, 3.0, 8.0]) },
        Cuboid { grow: 0.2, ..cuboid([0.0, 5.0], [5.0, 20.0, 5.0], [6.0, 1.0, 6.0]) },
    ];
    let lid = |y| part([1.0, y, 1.0], vec![cuboid([-14.0, 13.0], [0.0; 3], [14.0, 0.0, 14.0])]);
    let wall = |at, turn| Part {
        at,
        turn,
        boxes: vec![Cuboid { texture: 1, ..cuboid([1.0, 0.0], [0.0; 3], [14.0, 16.0, 0.0]) }],
    };
    Shape {
        parts: vec![
            Part { at: [0.0, 37.0, 16.0], turn: [half, 0.0, 0.0], boxes: neck },
            lid(0.0),
            lid(16.0),
            wall([15.0, 16.0, 1.0], [0.0, 0.0, half]),
            wall([1.0, 16.0, 1.0], [0.0, -quarter, half]),
            wall([15.0, 16.0, 15.0], [0.0, quarter, half]),
            wall([1.0, 16.0, 15.0], [half, 0.0, 0.0]),
        ],
        faces: Vec::new(),
        place: Place { scale: [1.0; 3], then: [0.0; 3] },
        textures: vec![(base, 32.0), (side, 16.0)],
        front_lit: true,
        tilt_of: vec![own],
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn byte(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// One face: its corners and each one's place in the texture, in pixels of the shape's own scale.
type Face = ([[f32; 3]; 4], [[f32; 2]; 4]);

/// A box's six faces, unfolded over the texture as the game unfolds them.
fn faces(b: &Cuboid) -> Vec<Face> {
    let g = b.grow;
    let lo = b.min.map(|v| v - g);
    let hi = [0, 1, 2].map(|i| b.min[i] + b.size[i] + g);
    let [w, h, d] = b.size;
    let [u, v] = b.uv;
    let at = |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    let (k, l, m) = (u + d, u + d + w, u + d + w + w);
    let (n, o) = (u + d + w + d, u + d + w + d + w);
    let (q, r) = (v + d, v + d + h);
    let face =
        |c: [[f32; 3]; 4], u1: f32, v1: f32, u2: f32, v2: f32| (c, [[u2, v1], [u1, v1], [u1, v2], [u2, v2]]);
    let mut out = Vec::with_capacity(6);
    if w > 0.0 && d > 0.0 {
        out.push(face([at(1, 0, 1), at(0, 0, 1), at(0, 0, 0), at(1, 0, 0)], k, v, l, q));
        out.push(face([at(1, 1, 0), at(0, 1, 0), at(0, 1, 1), at(1, 1, 1)], l, q, m, v));
    }
    if h > 0.0 && d > 0.0 {
        out.push(face([at(0, 0, 0), at(0, 0, 1), at(0, 1, 1), at(0, 1, 0)], u, q, k, r));
        out.push(face([at(1, 0, 1), at(1, 0, 0), at(1, 1, 0), at(1, 1, 1)], l, q, n, r));
    }
    if w > 0.0 && h > 0.0 {
        out.push(face([at(1, 0, 0), at(0, 0, 0), at(0, 1, 0), at(1, 1, 0)], k, q, l, r));
        if d > 0.0 {
            out.push(face([at(0, 0, 1), at(1, 0, 1), at(1, 1, 1), at(0, 1, 1)], n, q, o, r));
        }
    }
    out
}

/// Draws the shape as an inventory slot shows it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn draw(shape: &Shape, tilt: &Tilt) -> Image {
    let side = (PICTURE * FINE) as usize;
    let mut color = vec![[0u8; 4]; side * side];
    let mut depth = vec![f32::NEG_INFINITY; side * side];
    // A corner of the shape on the screen: right, up and towards the viewer, in blocks from the middle.
    let seen = |v: [f32; 3]| {
        let v = [0, 1, 2].map(|i| v[i] / 16.0 * shape.place.scale[i] + shape.place.then[i] - 0.5);
        let v = apply(&tilt.turn, [0, 1, 2].map(|i| v[i] * tilt.scale[i]));
        [0, 1, 2].map(|i| v[i] + tilt.by[i])
    };
    let mut all: Vec<(usize, Face)> = shape.faces.clone();
    for p in &shape.parts {
        let turn = times(&times(&about_z(p.turn[2]), &about_y(p.turn[1])), &about_x(p.turn[0]));
        let put = |v: [f32; 3]| {
            let v = apply(&turn, v);
            [0, 1, 2].map(|i| v[i] + p.at[i])
        };
        for b in &p.boxes {
            all.extend(faces(b).into_iter().map(|(c, uvs)| (b.texture, (c.map(put), uvs))));
        }
    }
    for (texture, (corners, uvs)) in all {
        let (texture, usual) = &shape.textures[texture];
        let finer = texture.width as f32 / usual;
        let c = corners.map(seen);
        let edge = |i: usize| [0, 1, 2].map(|k| c[i][k] - c[0][k]);
        let (a, d) = (edge(1), edge(3));
        let area = a[0] * d[1] - a[1] * d[0];
        if area.abs() < 1e-7 {
            continue;
        }
        let light = if shape.front_lit { 1.0 } else { lit(a, d, &tilt.turn) };
        let pixel = |v: f32| (v + 0.5) * side as f32;
        let xs = c.map(|p| pixel(p[0]));
        let ys = c.map(|p| side as f32 - pixel(p[1]));
        let span = |v: &[f32; 4]| {
            let lo = v.iter().copied().fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let hi = v.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil().min(side as f32);
            (lo, hi.max(0.0) as usize)
        };
        let ((x0, x1), (y0, y1)) = (span(&xs), span(&ys));
        for y in y0..y1 {
            for x in x0..x1 {
                let at = [
                    (x as f32 + 0.5) / side as f32 - 0.5 - c[0][0],
                    0.5 - (y as f32 + 0.5) / side as f32 - c[0][1],
                ];
                // How far along each edge from the first corner.
                let s = (at[0] * d[1] - at[1] * d[0]) / area;
                let t = (a[0] * at[1] - a[1] * at[0]) / area;
                if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                    continue;
                }
                let near = c[0][2] + s * a[2] + t * d[2];
                let i = y * side + x;
                if near <= depth[i] {
                    continue;
                }
                let uv = [0, 1]
                    .map(|k| (uvs[0][k] + s * (uvs[1][k] - uvs[0][k]) + t * (uvs[3][k] - uvs[0][k])) * finer);
                let (w, h) = (texture.width as i32, texture.height as i32);
                let (tx, ty) = ((uv[0].floor() as i32).rem_euclid(w), (uv[1].floor() as i32).rem_euclid(h));
                let from = ((ty * w + tx) * 4) as usize;
                let Some(&[r, g, b, alpha]) = texture.rgba.get(from..from + 4).and_then(|s| s.first_chunk())
                else {
                    continue;
                };
                if alpha < 26 {
                    continue;
                }
                depth[i] = near;
                color[i] =
                    [byte(f32::from(r) * light), byte(f32::from(g) * light), byte(f32::from(b) * light), 255];
            }
        }
    }
    // Made small: each pixel the mean of the fine ones in it.
    let fine = FINE as usize;
    let mut rgba = Vec::with_capacity((PICTURE * PICTURE * 4) as usize);
    for y in 0..PICTURE as usize {
        for x in 0..PICTURE as usize {
            let mut sum = [0u32; 4];
            for row in 0..fine {
                for c in &color[(y * fine + row) * side + x * fine..][..fine] {
                    if c[3] > 0 {
                        for k in 0..4 {
                            sum[k] += u32::from(c[k]);
                        }
                    }
                }
            }
            let solid = sum[3] / 255;
            let mean = |v: u32| u8::try_from(v / solid.max(1)).unwrap_or(255);
            let alpha = u8::try_from(sum[3] / (FINE * FINE)).unwrap_or(255);
            rgba.extend([mean(sum[0]), mean(sum[1]), mean(sum[2]), alpha]);
        }
    }
    Image { width: PICTURE, height: PICTURE, rgba }
}

/// How bright a face is, as the palette draws a cube's: the top full, the
/// side to the viewer's left brighter than the one to the right.
fn lit(a: [f32; 3], d: [f32; 3], tilt: &Turn) -> f32 {
    let mut n = [a[1] * d[2] - a[2] * d[1], a[2] * d[0] - a[0] * d[2], a[0] * d[1] - a[1] * d[0]];
    let long = n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    // Towards the viewer, whichever way the face winds.
    let sign = if n[2] < 0.0 { -1.0 } else { 1.0 };
    n = n.map(|v| v * sign / long);
    let up = (0..3).map(|k| n[k] * tilt[k][1]).sum::<f32>();
    let side = 0.7 - 0.141_42 * (n[0] - up * tilt[0][1]) / (1.0 - up * up).max(1e-6).sqrt();
    let share = up * up;
    share * if up > 0.0 { 1.0 } else { 0.5 } + (1.0 - share) * side
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: u32, height: u32, rgb: [u8; 3]) -> Image {
        let pixel = [rgb[0], rgb[1], rgb[2], 255];
        Image { width, height, rgba: pixel.repeat((width * height) as usize) }
    }

    fn block_tilt() -> Tilt {
        let turn = times(&about_x(30f32.to_radians()), &about_y(45f32.to_radians()));
        Tilt { turn, scale: [0.625; 3], by: [0.0; 3] }
    }

    fn at(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width + x) * 4) as usize;
        image.rgba[i..i + 4].try_into().unwrap()
    }

    /// A block of the whole size, seen as a palette's cube: its top bright, the left side brighter than the right.
    #[test]
    fn a_cube_is_lit_from_above_and_fills_its_slot() {
        let shape = Shape {
            parts: vec![part([0.0; 3], vec![cuboid([0.0, 0.0], [0.0; 3], [16.0; 3])])],
            faces: Vec::new(),
            place: Place { scale: [1.0; 3], then: [0.0; 3] },
            textures: vec![(plain(64, 64, [200, 200, 200]), 64.0)],
            front_lit: false,
            tilt_of: Vec::new(),
        };
        let icon = draw(&shape, &block_tilt());
        let (top, left, right) = (at(&icon, 32, 16), at(&icon, 18, 42), at(&icon, 46, 42));
        assert_eq!((top, left, right), ([200, 200, 200, 255], [160, 160, 160, 255], [120, 120, 120, 255]));
        assert_eq!(at(&icon, 0, 0)[3], 0, "nothing in the corner");
        let wide = (0..64).filter(|&x| at(&icon, x, 32)[3] > 0).count();
        assert!((54..=60).contains(&wide), "{wide} pixels wide");
    }

    /// Nearer faces cover farther ones whatever the order they are drawn in.
    #[test]
    fn what_is_nearer_covers() {
        let near = cuboid([0.0, 0.0], [4.0, 4.0, 12.0], [8.0, 8.0, 1.0]);
        let far = Cuboid { texture: 1, ..cuboid([0.0, 0.0], [4.0, 4.0, 2.0], [8.0, 8.0, 1.0]) };
        for boxes in [vec![near, far], vec![far, near]] {
            let shape = Shape {
                parts: vec![part([0.0; 3], boxes)],
                faces: Vec::new(),
                place: Place { scale: [1.0; 3], then: [0.0; 3] },
                textures: vec![(plain(64, 64, [255, 0, 0]), 64.0), (plain(64, 64, [0, 0, 255]), 64.0)],
                front_lit: true,
                tilt_of: Vec::new(),
            };
            let flat = Tilt { turn: about_x(0.0), scale: [1.0; 3], by: [0.0; 3] };
            assert_eq!(at(&draw(&shape, &flat), 32, 32), [255, 0, 0, 255]);
        }
    }
}
