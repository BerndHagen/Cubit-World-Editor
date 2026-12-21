/**
 * Selections other than a box, and the region an operation works on: a
 * lasso (corners clicked on the ground, extruded between two heights) or
 * what the magic wand selected, the convex hull of clicked corners, and
 * several selections at once. The box itself is `Corners` (edit.ts); its
 * form says whether the selection is the box or what is inscribed in it.
 */
import type { Dimension, RegionSpec, SmoothOperation, StackOperation } from '../shared/api';
import { boxOf, boxSize, boxVolume, maskList, type Box, type Corners, type Vec3 } from './edit.ts';
import { formatCount } from './format.ts';

/** What a box selection holds: the whole box, or the ellipsoid or upright cylinder that touches its sides. */
export type BoxForm = 'box' | 'ellipsoid' | 'cylinder';

export type Shape =
  /** The convex hull of its corners. */
  | { kind: 'convex'; points: Vec3[] }
  | { kind: 'lasso'; points: [number, number][]; minY: number; maxY: number }
  /** The blocks joined to `start` (a `state`) that are the same block, or with `exact` the same state. */
  | { kind: 'wand'; blocks: number; complete: boolean; bounds: Box; start: Vec3; state: string; exact: boolean; outline: Vec3[] | null; outlineStep: number; hole?: boolean };

/** The magic wand's hole as it starts: a small one, filled whole. */
export const DEFAULT_HOLE = { radius: 16, depth: 64, around: true };
export const HOLE_RADIUS_MAX = 64;

/** The lasso with one more corner, at a clicked block; its heights grow to hold the block. */
export function lassoAdd(shape: Shape | null, block: Vec3): Shape {
  if (shape?.kind !== 'lasso') return { kind: 'lasso', points: [[block[0], block[2]]], minY: block[1], maxY: block[1] };
  const last = shape.points[shape.points.length - 1];
  const points: [number, number][] = last && last[0] === block[0] && last[1] === block[2] ? shape.points : [...shape.points, [block[0], block[2]]];
  return { kind: 'lasso', points, minY: Math.min(shape.minY, block[1]), maxY: Math.max(shape.maxY, block[1]) };
}

/** The most corners a convex selection has. */
export const HULL_POINTS = 64;

/** The convex selection with one more corner; the same shape when the block is one already or it is full. */
export function convexAdd(shape: Shape | null, block: Vec3): Shape {
  if (shape?.kind !== 'convex') return { kind: 'convex', points: [block] };
  if (shape.points.length >= HULL_POINTS || shape.points.some((p) => p.every((v, i) => v === block[i]))) return shape;
  return { kind: 'convex', points: [...shape.points, block] };
}

/** The lasso or convex selection without its last corner; null once none is left. */
export function lassoUndo(shape: Shape): Shape | null {
  if (shape.kind === 'wand' || shape.points.length <= 1) return null;
  if (shape.kind === 'lasso') return { ...shape, points: shape.points.slice(0, -1) };
  return { kind: 'convex', points: shape.points.slice(0, -1) };
}

/**
 * The same corners as a lasso's columns or as a convex hull: a lasso's hull
 * has each corner at its lowest and highest height, a hull's columns reach
 * from its lowest corner to its highest. Past the most corners a hull has,
 * only the first are taken.
 */
export function lassoAs(kind: 'lasso' | 'convex', shape: Shape | null): Shape | null {
  if (!shape || shape.kind === 'wand' || shape.kind === kind) return shape;
  if (shape.kind === 'convex') {
    const columns = new Map(shape.points.map((p) => [`${p[0]} ${p[2]}`, [p[0], p[2]] as [number, number]]));
    const ys = shape.points.map((p) => p[1]);
    return { kind: 'lasso', points: [...columns.values()], minY: Math.min(...ys), maxY: Math.max(...ys) };
  }
  const heights = shape.minY === shape.maxY ? [shape.minY] : [shape.minY, shape.maxY];
  const points = shape.points.flatMap(([x, z]) => heights.map((y) => [x, y, z] as Vec3)).slice(0, HULL_POINTS);
  return { kind: 'convex', points };
}

/** A selection kept while another is made: several are worked on at once. */
export interface SelectionPart {
  region: RegionSpec;
  bounds: Box;
  /** What draws it. */
  lines: Vec3[];
}

/** The most selections at once. */
export const PARTS_MAX = 64;

/** The region of the kept selections and the current one together; null without any. */
export function joinedRegion(parts: readonly SelectionPart[], current: RegionSpec | null): RegionSpec | null {
  const all = [...parts.map((p) => p.region), ...(current ? [current] : [])];
  return all.length > 1 ? { kind: 'union', parts: all } : (all[0] ?? null);
}

/** The box that holds the kept selections and the current one. */
export function joinedBounds(parts: readonly SelectionPart[], current: Box | null): Box | null {
  const all = [...parts.map((p) => p.bounds), ...(current ? [current] : [])];
  if (all.length === 0) return null;
  const pick = (f: (...v: number[]) => number, side: 'min' | 'max') => [0, 1, 2].map((i) => f(...all.map((b) => b[side][i]!))) as Vec3;
  return { min: pick(Math.min, 'min'), max: pick(Math.max, 'max') };
}

/** The box that holds the selection. */
export function selectionBounds(corners: Corners | null, shape: Shape | null): Box | null {
  if (shape?.kind === 'wand') return shape.bounds;
  if (shape?.kind === 'lasso') {
    const xs = shape.points.map((p) => p[0]);
    const zs = shape.points.map((p) => p[1]);
    return { min: [Math.min(...xs), shape.minY, Math.min(...zs)], max: [Math.max(...xs), shape.maxY, Math.max(...zs)] };
  }
  if (shape?.kind === 'convex') {
    const pick = (f: (...v: number[]) => number) => [0, 1, 2].map((i) => f(...shape.points.map((p) => p[i]!))) as Vec3;
    return { min: pick(Math.min), max: pick(Math.max) };
  }
  return corners?.b ? boxOf(corners) : null;
}

/** The region an operation on the selection works on; null without a selection. */
export function selectionRegion(corners: Corners | null, shape: Shape | null, form: BoxForm = 'box'): RegionSpec | null {
  if (shape?.kind === 'wand') return { kind: 'wand' };
  if (shape?.kind === 'lasso') return { kind: 'prism', points: shape.points, minY: shape.minY, maxY: shape.maxY };
  if (shape?.kind === 'convex') return { kind: 'convex', points: shape.points };
  if (!corners?.b) return null;
  const box = boxOf(corners);
  if (form !== 'box') return { kind: 'inscribed', from: box.min, to: box.max, shape: form };
  return { kind: 'box', from: box.min, to: box.max };
}

/**
 * An outline from the core (the magic wand's, a lasso's) as points for the
 * renderer: nine numbers an edge, from and to (block corners) and which
 * way is out of the blocks, each edge moved `pad` that way so it is drawn
 * just outside the faces it lies on. Null stays null.
 */
export function outlinePoints(flat: readonly number[] | null, pad: number): Vec3[] | null {
  if (!flat) return null;
  const out: Vec3[] = [];
  for (let i = 0; i + 8 < flat.length; i += 9) {
    const shift = [flat[i + 6]! * pad, flat[i + 7]! * pad, flat[i + 8]! * pad];
    out.push([flat[i]! + shift[0]!, flat[i + 1]! + shift[1]!, flat[i + 2]! + shift[2]!], [flat[i + 3]! + shift[0]!, flat[i + 4]! + shift[1]!, flat[i + 5]! + shift[2]!]);
  }
  return out;
}

/**
 * A lasso drawn as its corners' polygon through their block centres, at
 * the bottom and top of its height range (moved `pad` out), with an
 * upright at each corner: only an approximation of the columns it selects,
 * for a lasso too large for the core to outline (past 16 million columns).
 */
export function lassoLines(shape: Shape & { kind: 'lasso' }, pad: number): Vec3[] {
  const out: Vec3[] = [];
  const pts = shape.points.map(([x, z]) => [x + 0.5, z + 0.5] as const);
  const [y0, y1] = [shape.minY - pad, shape.maxY + 1 + pad];
  const n = pts.length;
  for (let i = 0; i < n; i++) {
    const a = pts[i]!;
    const b = pts[(i + 1) % n]!;
    if (n > 1 && !(n === 2 && i === 1)) out.push([a[0], y0, a[1]], [b[0], y0, b[1]], [a[0], y1, a[1]], [b[0], y1, b[1]]);
    out.push([a[0], y0, a[1]], [a[0], y1, a[1]]);
  }
  return out;
}

/**
 * While corners are placed, with the cursor on `block`: the lines a click
 * there would add, from the last corner's centre to the block's, from there
 * back to the first, and an upright, at the bottom and top of the heights
 * the click would give the lasso (moved `pad` out). Null when `block` is
 * the last corner, where a click adds none.
 */
export function lassoReach(shape: Shape & { kind: 'lasso' }, block: Vec3, pad: number): Vec3[] | null {
  const grown = lassoAdd(shape, block) as Shape & { kind: 'lasso' };
  if (grown.points.length === shape.points.length) return null;
  const [y0, y1] = [grown.minY - pad, grown.maxY + 1 + pad];
  const centre = ([x, z]: readonly [number, number]) => [x + 0.5, z + 0.5] as const;
  const c = centre([block[0], block[2]]);
  const ends = [centre(shape.points[shape.points.length - 1]!), ...(shape.points.length > 1 ? [centre(shape.points[0]!)] : [])];
  const reach: Vec3[] = [];
  for (const e of ends) reach.push([e[0], y0, e[1]], [c[0], y0, c[1]], [e[0], y1, e[1]], [c[0], y1, c[1]]);
  reach.push([c[0], y0, c[1]], [c[0], y1, c[1]]);
  return reach;
}

/** The length of a measured line between two blocks' centres, and its steps along each axis. */
export function measure(a: Vec3, b: Vec3): { distance: number; dx: number; dy: number; dz: number; blocks: number } {
  const [dx, dy, dz] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  return { distance: Math.hypot(dx, dy, dz), dx, dy, dz, blocks: Math.max(Math.abs(dx), Math.abs(dy), Math.abs(dz)) + 1 };
}

/** The six ways a stack can go. */
export type StackDirection = 'up' | 'down' | 'north' | 'south' | 'west' | 'east';
export const STACK_DIRECTIONS: readonly StackDirection[] = ['up', 'down', 'north', 'south', 'west', 'east'];
const STEP: Record<StackDirection, Vec3> = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] };
export const STACK_MAX = 256;

/** The box the copies of a stack cover, the selection's own box left out. */
export function stackBox(bounds: Box, direction: StackDirection, count: number): Box {
  const step = STEP[direction];
  const size = [0, 1, 2].map((i) => bounds.max[i]! - bounds.min[i]! + 1);
  const min = [...bounds.min] as Vec3;
  const max = [...bounds.max] as Vec3;
  for (let i = 0; i < 3; i++) {
    const shift = step[i]! * size[i]!;
    if (shift > 0) {
      min[i] = bounds.max[i]! + 1;
      max[i] = bounds.max[i]! + shift * count;
    } else if (shift < 0) {
      max[i] = bounds.min[i]! - 1;
      min[i] = bounds.min[i]! + shift * count;
    }
  }
  return { min, max };
}

export function stackOperation(dimension: Dimension, region: RegionSpec, direction: StackDirection, count: number, includeAir: boolean, biomes = false): StackOperation {
  return { name: `Stack ${count} ${count === 1 ? 'copy' : 'copies'} ${direction === 'up' || direction === 'down' ? direction : `to the ${direction}`}`, dimension, region, count, direction: [...STEP[direction]], includeAir, biomes };
}

export const passes = (n: number) => `${n} ${n === 1 ? 'pass' : 'passes'}`;
export const PASSES_MAX = 20;

/** Smoothing: the ground of a region evened out; `ground` names the blocks that count as ground, empty for every block but air. */
export function smoothOperation(dimension: Dimension, region: RegionSpec, iterations: number, ground: string, name = `Smooth, ${passes(iterations)}`): SmoothOperation {
  return { name, dimension, region, iterations, mask: maskList(ground) };
}

/**
 * While a box has its first corner only: the box it would be with the
 * block under the cursor as the other corner, so it grows as the cursor
 * moves; the corner alone without a block under the cursor. Null otherwise.
 */
export function growingBox(corners: Corners | null, hover: Vec3 | null): Box | null {
  if (!corners || corners.b) return null;
  return boxOf({ a: corners.a, b: hover ?? corners.a });
}

/** What the box tool's hint says: how to start, the corner set and what next, or the box chosen. */
export function boxHint(corners: Corners | null, form: BoxForm = 'box'): string {
  if (!corners) return 'Drag from one block to another to select the box between them, or click a block for each corner.';
  if (!corners.b) {
    const [x, y, z] = corners.a;
    return `First corner at ${x} ${y} ${z}. Now click the opposite corner; Esc starts again.`;
  }
  const box = boxOf(corners);
  const what = form === 'box' ? `${boxSize(box).join(' x ')}, ${formatCount(boxVolume(box))} blocks` : `the ${form} in ${boxSize(box).join(' x ')}`;
  return `Selected ${what}. Choose what to do on the right; drag a face to resize, Ctrl+drag to move, or click to start a new box.`;
}
