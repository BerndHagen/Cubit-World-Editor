/**
 * WGSL for the viewport. The vertex shaders read the records cubit-mesh
 * writes (see crates/cubit-mesh/src/lib.rs) straight from a storage buffer:
 * six vertices per face or quad, two triangles.
 */
export const SHADER = /* wgsl */ `
struct Camera {
  view_proj: mat4x4f,
  eye_block: vec4i,
  eye_frac: vec4f,
  // Fog start and end distances; z: the cut height, above which blocks are not drawn.
  fog: vec4f,
  sky: vec4f,
};
@group(0) @binding(0) var<uniform> cam: Camera;
@group(0) @binding(1) var atlas: texture_2d_array<f32>;
@group(0) @binding(2) var pixels: sampler;

struct Column {
  origin: vec4i,
  offsets: vec4u,
};
@group(1) @binding(0) var<uniform> column: Column;
@group(1) @binding(1) var<storage, read> words: array<u32>;

// Which of the column's four lists a pipeline draws, and whether it blends.
override LIST: u32 = 0u;
override TRANSLUCENT: bool = false;
// A paste preview's opacity.
override GHOST_ALPHA: f32 = 0.6;
// A paste preview leans toward the paste box's amber, so it is not taken for blocks already placed.
const GHOST_TINT = vec3f(0.95, 0.72, 0.29);

struct VOut {
  // Invariant: a paste preview draws its depth, then its colour where the depth is equal.
  @builtin(position) @invariant pos: vec4f,
  @location(0) uv: vec2f,
  @location(1) @interpolate(flat) layer: u32,
  @location(2) color: vec3f,
  @location(3) dist: f32,
  // The height of the block the face or quad belongs to, for the cut.
  @location(4) @interpolate(flat) block_y: i32,
};

// Unit face corners in the game's vertex order: down, up, north, south, west, east.
const CORNERS = array<vec3f, 24>(
  vec3f(0, 0, 1), vec3f(0, 0, 0), vec3f(1, 0, 0), vec3f(1, 0, 1),
  vec3f(0, 1, 0), vec3f(0, 1, 1), vec3f(1, 1, 1), vec3f(1, 1, 0),
  vec3f(1, 1, 0), vec3f(1, 0, 0), vec3f(0, 0, 0), vec3f(0, 1, 0),
  vec3f(0, 1, 1), vec3f(0, 0, 1), vec3f(1, 0, 1), vec3f(1, 1, 1),
  vec3f(0, 1, 0), vec3f(0, 0, 0), vec3f(0, 0, 1), vec3f(0, 1, 1),
  vec3f(1, 1, 1), vec3f(1, 0, 1), vec3f(1, 0, 0), vec3f(1, 1, 0),
);
const BASE_UV = array<vec2f, 4>(vec2f(0, 0), vec2f(0, 1), vec2f(1, 1), vec2f(1, 0));
// The game's directional shading and Cubit's four ambient occlusion levels.
const SHADE = array<f32, 6>(0.5, 1.0, 0.8, 0.8, 0.6, 0.6);
const OCCLUSION = array<f32, 4>(0.5, 0.65, 0.8, 1.0);
const TRI = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
const TRI_FLIP = array<u32, 6>(1u, 2u, 3u, 1u, 3u, 0u);

fn rgb565(c: u32) -> vec3f {
  return vec3f(f32((c >> 11u) & 31u) / 31.0, f32((c >> 5u) & 63u) / 63.0, f32(c & 31u) / 31.0);
}

fn place(local: vec3f) -> vec3f {
  return vec3f(column.origin.xyz - cam.eye_block.xyz) + local - cam.eye_frac.xyz;
}

@vertex
fn face_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
  var corners = CORNERS;
  var base_uv = BASE_UV;
  var shade = SHADE;
  var occlusion = OCCLUSION;
  var tri = TRI;
  var tri_flip = TRI_FLIP;
  let at = column.offsets[LIST] + ii * 2u;
  let w0 = words[at];
  let w1 = words[at + 1u];
  let block = vec3f(f32(w0 & 15u), f32((w0 >> 8u) & 511u), f32((w0 >> 4u) & 15u));
  let dir = (w0 >> 17u) & 7u;
  let corner = select(tri[vi], tri_flip[vi], ((w0 >> 31u) & 1u) == 1u);
  let local = block + corners[dir * 4u + corner];
  let orient = (w0 >> 28u) & 7u;
  var uv = base_uv[(corner + (orient & 3u)) % 4u];
  if ((orient & 4u) != 0u) {
    uv.x = 1.0 - uv.x;
  }
  var color = select(vec3f(1.0), rgb565((w1 >> 12u) & 65535u), ((w1 >> 28u) & 1u) == 1u);
  let shaded = ((w1 >> 29u) & 1u) == 1u;
  color *= select(1.0, shade[dir], shaded) * occlusion[(w0 >> (20u + corner * 2u)) & 3u];
  let rel = place(local);
  var out: VOut;
  out.pos = cam.view_proj * vec4f(rel, 1.0);
  out.uv = uv;
  out.layer = w1 & 4095u;
  out.color = color;
  out.dist = length(rel.xz);
  out.block_y = column.origin.y + i32(block.y);
  return out;
}

@vertex
fn quad_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
  var tri = TRI;
  let at = column.offsets[LIST] + ii * 14u;
  let corner = tri[vi];
  let a = words[at + corner * 3u];
  let b = words[at + corner * 3u + 1u];
  let c = words[at + corner * 3u + 2u];
  let local = vec3f(f32(a & 65535u), f32(b & 65535u), f32(a >> 16u)) / 128.0 - vec3f(8.0);
  let info = words[at + 12u];
  let extra = words[at + 13u];
  var color = select(vec3f(1.0), rgb565((info >> 12u) & 65535u), ((info >> 28u) & 1u) == 1u);
  color *= f32(extra & 255u) / 255.0;
  let rel = place(local);
  var out: VOut;
  out.pos = cam.view_proj * vec4f(rel, 1.0);
  out.uv = vec2f(f32(b >> 16u), f32(c & 65535u)) / 8192.0 - vec2f(2.0);
  out.layer = info & 4095u;
  out.color = color;
  out.dist = length(rel.xz);
  // A quad belongs to the block its four corners' middle height is in.
  var y_sum = 0.0;
  for (var k = 0u; k < 4u; k++) {
    y_sum += f32(words[at + k * 3u + 1u] & 65535u);
  }
  out.block_y = column.origin.y + i32(floor(y_sum / 512.0 - 8.0));
  return out;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4f {
  let texel = textureSample(atlas, pixels, in.uv, in.layer);
  if ((!TRANSLUCENT && texel.a < 0.5) || f32(in.block_y) > cam.fog.z) {
    discard;
  }
  let fog = clamp((in.dist - cam.fog.x) / max(cam.fog.y - cam.fog.x, 1.0), 0.0, 1.0);
  let rgb = mix(texel.rgb * in.color, cam.sky.rgb, fog);
  return vec4f(rgb, select(1.0, texel.a, TRANSLUCENT));
}

@fragment
fn ghost_fs(in: VOut) -> @location(0) vec4f {
  let texel = textureSample(atlas, pixels, in.uv, in.layer);
  if (!TRANSLUCENT && texel.a < 0.5) {
    discard;
  }
  let fog = clamp((in.dist - cam.fog.x) / max(cam.fog.y - cam.fog.x, 1.0), 0.0, 1.0);
  let rgb = mix(mix(texel.rgb * in.color, GHOST_TINT, 0.25), cam.sky.rgb, fog);
  return vec4f(rgb, GHOST_ALPHA * select(1.0, texel.a, TRANSLUCENT));
}
`;

/**
 * The outline of the block under the cursor: its boxes' edges as lines,
 * relative to the block, drawn over the terrain like the game's.
 */
export const OUTLINE_SHADER = /* wgsl */ `
struct Camera {
  view_proj: mat4x4f,
  eye_block: vec4i,
  eye_frac: vec4f,
  fog: vec4f,
  sky: vec4f,
};
@group(0) @binding(0) var<uniform> cam: Camera;

struct Outline {
  origin: vec4i,
  color: vec4f,
};
@group(1) @binding(0) var<uniform> outline: Outline;

@vertex
fn outline_vs(@location(0) local: vec3f) -> @builtin(position) vec4f {
  let rel = vec3f(outline.origin.xyz - cam.eye_block.xyz) + local - cam.eye_frac.xyz;
  return cam.view_proj * vec4f(rel, 1.0);
}

@fragment
fn outline_fs() -> @location(0) vec4f {
  return outline.color;
}
`;
