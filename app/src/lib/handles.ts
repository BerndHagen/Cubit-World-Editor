/**
 * Boxes held in the view: their faces are handles. A selection's face is
 * dragged to grow or shrink it, or with Ctrl to move the whole box; what has
 * its size already (a paste, the blocks of Move, a shape, a mob) follows the
 * pointer by any face: the top across the ground, a wall sideways, up and
 * down; with Ctrl it is pushed or pulled the way the face looks. The arrow
 * keys do the same a block at a time.
 */
import type { Box, Vec3 } from './edit';

/** A face of the box: the axis it faces along (0 x, 1 y, 2 z) and which end. */
export interface Face {
  axis: 0 | 1 | 2;
  side: -1 | 1;
}

type V = readonly [number, number, number];

/**
 * Where a ray first enters the box, which covers whole blocks from `min` to
 * `max` inclusive; null when it misses or starts inside it.
 */
export function rayBox(origin: V, dir: V, box: Box): { t: number; face: Face; point: Vec3 } | null {
  let near = -Infinity;
  let far = Infinity;
  let face: Face | null = null;
  for (const axis of [0, 1, 2] as const) {
    const lo = box.min[axis]!;
    const hi = box.max[axis]! + 1;
    const o = origin[axis];
    const d = dir[axis];
    if (Math.abs(d) < 1e-12) {
      if (o < lo || o > hi) return null;
      continue;
    }
    let t0 = (lo - o) / d;
    let t1 = (hi - o) / d;
    let side: -1 | 1 = -1;
    if (t0 > t1) {
      [t0, t1] = [t1, t0];
      side = 1;
    }
    if (t0 > near) {
      near = t0;
      face = { axis, side };
    }
    far = Math.min(far, t1);
    if (near > far) return null;
  }
  if (!face || near <= 0) return null;
  const point = [0, 1, 2].map((i) => origin[i]! + dir[i]! * near) as Vec3;
  return { t: near, face, point };
}

/**
 * How far along the face's axis the ray passes closest to the line through
 * `start` along that axis: the drag's length in blocks, unrounded.
 */
export function dragAlong(axis: 0 | 1 | 2, start: V, origin: V, dir: V): number {
  // Closest points of two lines: L1 = start + s * e, L2 = origin + t * dir.
  const e = [0, 0, 0];
  e[axis] = 1;
  const w = [0, 1, 2].map((i) => start[i]! - origin[i]!);
  const b = dir[axis];
  const c = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
  const d = w[axis]!;
  const f = dir[0] * w[0]! + dir[1] * w[1]! + dir[2] * w[2]!;
  const denominator = c - b * b;
  // Looking straight along the axis, the drag has no length to give.
  if (denominator < 1e-9 * c) return 0;
  return (b * f - c * d) / denominator;
}

/** A side is seen too flat past this slope for a drag on it to say where to. */
const FLATTEST = 0.02;
/** The farthest one drag goes. */
const FARTHEST = 1024;

/**
 * How far a drag goes within the side it holds, so the point grabbed stays
 * under the pointer: from `start`, along the two axes the side spans; null
 * where the ray does not meet the side's plane ahead.
 */
export function dragWithin(axis: 0 | 1 | 2, start: V, origin: V, dir: V): Vec3 | null {
  if (Math.abs(dir[axis]) < FLATTEST * Math.hypot(dir[0], dir[1], dir[2])) return null;
  const t = (start[axis] - origin[axis]) / dir[axis];
  if (t <= 0) return null;
  const by = [0, 1, 2].map((i) => (i === axis ? 0 : origin[i]! + dir[i]! * t - start[i]!)) as Vec3;
  return Math.hypot(...by) > FARTHEST ? null : by;
}

/** The box with one face moved by `blocks`; it keeps at least one block. */
export function resize(box: Box, face: Face, blocks: number): Box {
  const min = [...box.min] as Vec3;
  const max = [...box.max] as Vec3;
  if (face.side === 1) max[face.axis] = Math.max(min[face.axis]!, max[face.axis]! + blocks);
  else min[face.axis] = Math.min(max[face.axis]!, min[face.axis]! + blocks);
  return { min, max };
}

/** The face's outline as line segments, a little off the face, so it shows over the box's own. */
export function faceLines(box: Box, face: Face, pad: number): Vec3[] {
  const lo = box.min.map((v) => v - pad) as Vec3;
  const hi = box.max.map((v) => v + 1 + pad) as Vec3;
  const fixed = face.side === 1 ? hi[face.axis] : lo[face.axis];
  const [u, v] = ([0, 1, 2] as const).filter((a) => a !== face.axis) as [0 | 1 | 2, 0 | 1 | 2];
  const at = (cu: number, cv: number): Vec3 => {
    const p = [0, 0, 0] as Vec3;
    p[face.axis] = fixed;
    p[u] = cu;
    p[v] = cv;
    return p;
  };
  const corners = [at(lo[u], lo[v]), at(hi[u], lo[v]), at(hi[u], hi[v]), at(lo[u], hi[v])];
  // The rectangle and its diagonals, so the face reads as a surface to grab.
  return [0, 1, 2, 3].flatMap((i) => [corners[i]!, corners[(i + 1) % 4]!]).concat([corners[0]!, corners[2]!, corners[1]!, corners[3]!]);
}

/** The key's direction on the ground as an axis and sign, seen from a camera turned by `yaw` (0 looks north, -z). */
export function keyDirection(key: string, yaw: number): { axis: 0 | 1 | 2; sign: -1 | 1 } | null {
  if (key === 'PageUp') return { axis: 1, sign: 1 };
  if (key === 'PageDown') return { axis: 1, sign: -1 };
  const turn = { ArrowUp: 0, ArrowLeft: Math.PI / 2, ArrowDown: Math.PI, ArrowRight: -Math.PI / 2 }[key];
  if (turn === undefined) return null;
  const a = yaw + turn;
  const x = -Math.sin(a);
  const z = -Math.cos(a);
  return Math.abs(x) >= Math.abs(z) ? { axis: 0, sign: x > 0 ? 1 : -1 } : { axis: 2, sign: z > 0 ? 1 : -1 };
}
