/**
 * Matrices for the viewport, column-major as WGSL expects. The camera sits at
 * the origin and the world moves around it, so coordinates stay small and
 * exact however far from 0, 0 the camera flies.
 */

export type Mat4 = Float32Array;

/**
 * A perspective projection with reversed depth and no far plane: depth is 1
 * at `near` and approaches 0 with distance, which keeps far terrain precise.
 */
export function perspective(fovY: number, aspect: number, near: number): Mat4 {
  const f = 1 / Math.tan(fovY / 2);
  // prettier-ignore
  return new Float32Array([
    f / aspect, 0, 0, 0,
    0, f, 0, 0,
    0, 0, 0, -1,
    0, 0, near, 0,
  ]);
}

/** The direction the camera faces: yaw 0 looks north (-z), pitch up is positive. */
export function forward(yaw: number, pitch: number): [number, number, number] {
  return [-Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), -Math.cos(yaw) * Math.cos(pitch)];
}

type Vec3 = [number, number, number];

/** The camera's right, up and forward directions. */
export function basis(yaw: number, pitch: number): { right: Vec3; up: Vec3; forward: Vec3 } {
  const [fx, fy, fz] = forward(yaw, pitch);
  // right = forward x up, normalised; up = right x forward.
  let rx = -fz;
  let rz = fx;
  const rl = Math.hypot(rx, rz) || 1;
  rx /= rl;
  rz /= rl;
  return { right: [rx, 0, rz], up: [-rz * fy, rz * fx - rx * fz, rx * fy], forward: [fx, fy, fz] };
}

/**
 * The direction of the ray through a point of the view, given in normalised
 * device coordinates (-1 to 1, y up) for a perspective of `fovY` and `aspect`.
 */
export function rayThrough(yaw: number, pitch: number, fovY: number, aspect: number, ndcX: number, ndcY: number): Vec3 {
  const { right, up, forward: f } = basis(yaw, pitch);
  const t = Math.tan(fovY / 2);
  const [a, b] = [ndcX * t * aspect, ndcY * t];
  return [0, 1, 2].map((i) => f[i]! + right[i]! * a + up[i]! * b) as Vec3;
}

/** A rotation-only view matrix for a camera at the origin. */
export function view(yaw: number, pitch: number): Mat4 {
  const {
    right: [rx, , rz],
    up: [ux, uy, uz],
    forward: [fx, fy, fz],
  } = basis(yaw, pitch);
  // prettier-ignore
  return new Float32Array([
    rx, ux, -fx, 0,
    0, uy, -fy, 0,
    rz, uz, -fz, 0,
    0, 0, 0, 1,
  ]);
}

export function multiply(a: Mat4, b: Mat4): Mat4 {
  const out = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      let sum = 0;
      for (let k = 0; k < 4; k++) sum += a[k * 4 + r]! * b[c * 4 + k]!;
      out[c * 4 + r] = sum;
    }
  }
  return out;
}

/** The four side planes and the near plane of a view-projection matrix, as (a, b, c, d) with inside >= 0. */
export function frustumPlanes(m: Mat4): Float32Array[] {
  const row = (r: number) => [m[r]!, m[4 + r]!, m[8 + r]!, m[12 + r]!];
  const [r0, r1, r2, r3] = [row(0), row(1), row(2), row(3)];
  const plane = (a: number[], b: number[], sign: number) => new Float32Array(a.map((v, i) => v + sign * b[i]!));
  // Reversed depth: points in front of the near plane have z <= w.
  return [plane(r3!, r0!, 1), plane(r3!, r0!, -1), plane(r3!, r1!, 1), plane(r3!, r1!, -1), plane(r3!, r2!, -1)];
}

/** True when the box from `min` to `max` is at least partly inside every plane. */
export function boxVisible(planes: Float32Array[], min: number[], max: number[]): boolean {
  for (const p of planes) {
    const x = p[0]! >= 0 ? max[0]! : min[0]!;
    const y = p[1]! >= 0 ? max[1]! : min[1]!;
    const z = p[2]! >= 0 ? max[2]! : min[2]!;
    if (p[0]! * x + p[1]! * y + p[2]! * z + p[3]! < 0) return false;
  }
  return true;
}

/** The isometric angle: looking down the diagonal of a cube. */
export const STILL_PITCH = -Math.atan(1 / Math.SQRT2);
/** Looking north-west, so the south and east faces show, lit as the game lights them. */
export const STILL_YAW = Math.PI / 4;
/** Room around a picture's box, as a share of its half extent. */
export const STILL_MARGIN = 1.06;

/**
 * How `renderStill` frames the box from `min` to `max` (in blocks) in a
 * frame of `aspect` (width over height): the view's half extents in
 * blocks, the box's centre and the radius of the sphere around it.
 */
export function stillFraming(min: readonly [number, number, number], max: readonly [number, number, number], aspect: number) {
  const { right, up } = basis(STILL_YAW, STILL_PITCH);
  const centre = [0, 1, 2].map((k) => (min[k]! + max[k]!) / 2) as [number, number, number];
  let across = 0;
  let tall = 0;
  for (let i = 0; i < 8; i++) {
    const corner = [i & 1 ? max[0] : min[0], i & 2 ? max[1] : min[1], i & 4 ? max[2] : min[2]].map((v, k) => v - centre[k]!);
    across = Math.max(across, Math.abs(corner[0]! * right[0] + corner[1]! * right[1] + corner[2]! * right[2]));
    tall = Math.max(tall, Math.abs(corner[0]! * up[0] + corner[1]! * up[1] + corner[2]! * up[2]));
  }
  const halfWidth = Math.max(across, tall * aspect, 0.5) * STILL_MARGIN;
  const radius = Math.hypot(max[0] - min[0], max[1] - min[1], max[2] - min[2]) / 2;
  return { yaw: STILL_YAW, pitch: STILL_PITCH, halfWidth, halfHeight: halfWidth / aspect, centre, radius };
}
