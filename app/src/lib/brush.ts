/**
 * Painting with the pencil and the brush: a drag through the view is one
 * stroke, and a stroke is one operation on the blocks the tip passes over.
 * The pencil is the smallest brush, one block wide.
 */
import type { BrushShape, Dimension, EditOperation, RegionSpec, SmoothOperation } from '../shared/api';
import { patternEntries, maskItems, operationName, type Box, type PatternRow, type Vec3 } from './edit.ts';
import { passes, smoothOperation } from './selection.ts';

/** What a stroke does: set blocks to the pattern, even out the ground under it, or set the biome under it. */
export type BrushAction = 'paint' | 'smooth' | 'biome';
/** Where the tip sits for a block hit: on it (painting it over) or on the block before the face hit (building out). */
export type BrushPlace = 'on' | 'against';

export interface BrushSettings {
  shape: BrushShape;
  /** Blocks from the centre; the tip is about twice as wide. */
  radius: number;
  /** A cylinder's height in blocks. */
  height: number;
  action: BrushAction;
  place: BrushPlace;
  /** Smoothing passes per stroke. */
  passes: number;
}

export const DEFAULT_BRUSH: BrushSettings = { shape: 'sphere', radius: 3, height: 5, action: 'paint', place: 'on', passes: 2 };
export const RADIUS_MIN = 1;
export const RADIUS_MAX = 32;
export const HEIGHT_MAX = 64;
/** The most points a stroke keeps: the core takes 65,536. */
export const STROKE_MAX = 65_536;

/** The pencil's tip: the block itself. */
const PENCIL = { shape: 'sphere' as const, radius: 0.5 };

const NORMALS: Record<string, Vec3> = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] };

/** The tip's centre for a block hit on a face. */
export function tipAt(block: Vec3, face: string, place: BrushPlace): Vec3 {
  if (place === 'on') return [...block];
  const n = NORMALS[face] ?? [0, 1, 0];
  return [block[0] + n[0], block[1] + n[1], block[2] + n[2]];
}

/** The stroke with one more point, unless it is where the stroke already is or the stroke is full. */
export function addPoint(points: readonly Vec3[], p: Vec3): Vec3[] {
  const last = points[points.length - 1];
  if ((last && last[0] === p[0] && last[1] === p[1] && last[2] === p[2]) || points.length >= STROKE_MAX) return points as Vec3[];
  return [...points, p];
}

/** The steps a radius takes with [ and ]: one block at a time up to 8, then wider. */
export function nextRadius(radius: number, by: 1 | -1): number {
  const steps = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 20, 24, 32];
  const i = steps.findIndex((s) => s >= radius);
  const at = i < 0 ? steps.length - 1 : steps[i] === radius ? i : by > 0 ? i - 1 : i;
  return steps[Math.max(0, Math.min(steps.length - 1, at + by))]!;
}

/** The region a stroke covers. */
export function strokeRegion(points: readonly Vec3[], s: BrushSettings, pencil: boolean): RegionSpec {
  if (pencil) return { kind: 'brush', points: points.map((p) => [...p] as Vec3), ...PENCIL };
  return {
    kind: 'brush',
    points: points.map((p) => [...p] as Vec3),
    radius: s.radius,
    shape: s.shape,
    ...(s.shape === 'cylinder' ? { height: s.height } : {}),
  };
}

/** The box a stroke can reach: what the core reads, and what the operation reports as its target. */
export function strokeBounds(points: readonly Vec3[], s: BrushSettings, pencil: boolean): Box {
  const r = pencil ? 1 : Math.ceil(s.radius);
  const ry = pencil ? 1 : s.shape === 'cylinder' ? Math.floor(s.height / 2) : r;
  const reach = [r, ry, r];
  const lo = (i: number) => Math.min(...points.map((p) => p[i]!)) - reach[i]!;
  const hi = (i: number) => Math.max(...points.map((p) => p[i]!)) + reach[i]!;
  return { min: [lo(0), lo(1), lo(2)], max: [hi(0), hi(1), hi(2)] };
}

/** "Brush, sphere 3" or "Pencil". */
export function tipName(s: BrushSettings, pencil: boolean): string {
  if (pencil) return 'Pencil';
  return s.shape === 'cylinder' ? `Brush, cylinder ${s.radius} x ${s.height}` : `Brush, ${s.shape} ${s.radius}`;
}

/** A painting stroke: the pattern set where the tip went, only on the mask's blocks when there is one. */
export function paintOperation(dimension: Dimension, points: readonly Vec3[], s: BrushSettings, pencil: boolean, rows: readonly PatternRow[], mask: string): EditOperation {
  const bounds = strokeBounds(points, s, pencil);
  const masked = maskItems(mask);
  const what = operationName(masked.length > 0 ? 'replace' : 'fill', rows, mask).replace(/^Fill with /, '');
  return {
    name: `${tipName(s, pencil)}: ${what}`,
    dimension,
    from: bounds.min,
    to: bounds.max,
    pattern: patternEntries(rows),
    mask: masked.length > 0 ? masked : null,
    region: strokeRegion(points, s, pencil),
  };
}

/** A smoothing stroke. */
export function smoothStroke(dimension: Dimension, points: readonly Vec3[], s: BrushSettings, ground: string): SmoothOperation {
  const name = `Smooth, ${tipName(s, false).replace(/^Brush, /, 'brush ')}, ${passes(s.passes)}`;
  return smoothOperation(dimension, strokeRegion(points, s, false), s.passes, ground, name);
}

const circle = (c: Vec3, r: number, axis: 0 | 1 | 2, segments = 32): Vec3[] => {
  const out: Vec3[] = [];
  const [u, v] = axis === 0 ? [1, 2] : axis === 1 ? [0, 2] : [0, 1];
  for (let i = 0; i < segments; i++) {
    for (const k of [i, i + 1]) {
      const a = (k / segments) * Math.PI * 2;
      const p: Vec3 = [...c];
      p[u] = c[u]! + Math.cos(a) * r;
      p[v] = c[v]! + Math.sin(a) * r;
      out.push(p);
    }
  }
  return out;
};

const cubeEdges = (min: Vec3, max: Vec3): Vec3[] => {
  const out: Vec3[] = [];
  const corner = (bits: number): Vec3 => [bits & 1 ? max[0] : min[0], bits & 2 ? max[1] : min[1], bits & 4 ? max[2] : min[2]];
  for (let bits = 0; bits < 8; bits++) {
    for (const axis of [1, 2, 4]) if (!(bits & axis)) out.push(corner(bits), corner(bits | axis));
  }
  return out;
};

/**
 * The tip's outline around a block, as line segments in block coordinates:
 * three rings for a sphere, two rings and four uprights for a cylinder, the
 * edges for a cube or the pencil's block.
 */
export function tipLines(at: Vec3, s: BrushSettings, pencil: boolean): Vec3[] {
  const c: Vec3 = [at[0] + 0.5, at[1] + 0.5, at[2] + 0.5];
  if (pencil) return cubeEdges([...at], [at[0] + 1, at[1] + 1, at[2] + 1]);
  // The blocks inside have their centres within the radius: the outline runs half a block further out.
  const r = s.radius + 0.5;
  if (s.shape === 'cube') return cubeEdges([c[0] - r, c[1] - r, c[2] - r], [c[0] + r, c[1] + r, c[2] + r]);
  if (s.shape === 'sphere') return [...circle(c, r, 0), ...circle(c, r, 1), ...circle(c, r, 2)];
  const half = Math.floor(s.height / 2);
  const bottom: Vec3 = [c[0], at[1] - half, c[2]];
  const top: Vec3 = [c[0], at[1] + (s.height - half), c[2]];
  const uprights: Vec3[] = [];
  for (const [dx, dz] of [[r, 0], [-r, 0], [0, r], [0, -r]] as const) uprights.push([c[0] + dx, bottom[1], c[2] + dz], [c[0] + dx, top[1], c[2] + dz]);
  return [...circle(bottom, r, 1), ...circle(top, r, 1), ...uprights];
}

/** The path of a stroke through its blocks' centres, as line segments. */
export function strokeLines(points: readonly Vec3[]): Vec3[] {
  const out: Vec3[] = [];
  const centre = (p: Vec3): Vec3 => [p[0] + 0.5, p[1] + 0.5, p[2] + 0.5];
  for (let i = 1; i < points.length; i++) out.push(centre(points[i - 1]!), centre(points[i]!));
  return out;
}

/** Line segments as the renderer takes them: relative to a whole-block origin, so that far from 0 they keep their precision. */
export function linesRelative(lines: readonly Vec3[]): { origin: Vec3; data: Float32Array } {
  if (lines.length === 0) return { origin: [0, 0, 0], data: new Float32Array(0) };
  const origin: Vec3 = [Math.floor(lines[0]![0]), Math.floor(lines[0]![1]), Math.floor(lines[0]![2])];
  const data = new Float32Array(lines.length * 3);
  lines.forEach((p, i) => data.set([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], i * 3));
  return { origin, data };
}
