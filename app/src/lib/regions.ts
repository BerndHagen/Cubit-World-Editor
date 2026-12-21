/**
 * Region operations as the inspector holds them: a box grown, shrunk or
 * shifted by an amount; its walls or faces; shapes and lines placed with a
 * click; layers on the surface; and moving the selection. Turned into the
 * operations the core runs.
 */
import type { Dimension, EditOperation, FluidChoice, MoveOperation, OverlayOperation, RegionSpec, ShapeKind, ShapeSpec, TerrainOperation } from '../shared/api';
import { maskItems, maskLabel, maskList, patternEntries, shares, type Box, type PatternRow, type Vec3 } from './edit.ts';

// ----- The box by amounts --------------------------------------------------

/** Which sides of the box an amount works on: every side, the four around it, or one. */
export type AmountSide = 'all' | 'around' | 'up' | 'down' | 'north' | 'south' | 'west' | 'east';
export const AMOUNT_SIDES: readonly AmountSide[] = ['all', 'around', 'up', 'down', 'north', 'south', 'west', 'east'];
export type AmountAction = 'expand' | 'contract' | 'shift';
export const AMOUNT_MAX = 4096;

/** The axis and direction of each single side. */
const SIDE: Record<Exclude<AmountSide, 'all' | 'around'>, { axis: 0 | 1 | 2; sign: 1 | -1 }> = {
  up: { axis: 1, sign: 1 },
  down: { axis: 1, sign: -1 },
  north: { axis: 2, sign: -1 },
  south: { axis: 2, sign: 1 },
  west: { axis: 0, sign: -1 },
  east: { axis: 0, sign: 1 },
};

const sidesOf = (side: AmountSide) =>
  side === 'all' ? Object.values(SIDE) : side === 'around' ? [SIDE.north, SIDE.south, SIDE.west, SIDE.east] : [SIDE[side]];

/**
 * The box grown (expand) or shrunk (contract) by `n` blocks on the sides
 * named, or shifted `n` blocks towards them: WorldEdit's `//expand`,
 * `//contract`, `//outset`, `//inset` and `//shift`. Shrinking stops at one
 * block across, as a box cannot turn inside out: at the side that stays, or
 * in the middle when both sides of an axis close in. A shift towards
 * several sides moves along each of them.
 */
export function boxBy(box: Box, action: AmountAction, side: AmountSide, n: number): Box {
  const min = [...box.min] as Vec3;
  const max = [...box.max] as Vec3;
  for (const { axis, sign } of sidesOf(side)) {
    const by = action === 'contract' ? -n : n;
    if (action === 'shift') {
      min[axis] += sign * n;
      max[axis] += sign * n;
    } else if (sign > 0) max[axis] += by;
    else min[axis] -= by;
  }
  if (action === 'contract') {
    for (const axis of [0, 1, 2] as const) {
      if (min[axis] <= max[axis]) continue;
      const lowMoved = min[axis] !== box.min[axis];
      const highMoved = max[axis] !== box.max[axis];
      const at = lowMoved && highMoved ? Math.floor((box.min[axis] + box.max[axis]) / 2) : lowMoved ? box.max[axis] : box.min[axis];
      min[axis] = at;
      max[axis] = at;
    }
  }
  return { min, max };
}

/** The box reaching from the lowest to the highest height of the world, as `//expand vert`. */
export function fullHeight(box: Box, [bottom, top]: readonly [number, number]): Box {
  return { min: [box.min[0], bottom, box.min[2]], max: [box.max[0], top, box.max[2]] };
}

/** The whole chunks the box reaches, from the lowest height of the world to its highest, as `//chunk` selects them. */
export function wholeChunks(box: Box, [bottom, top]: readonly [number, number]): Box {
  const down = (v: number) => Math.floor(v / 16) * 16;
  return { min: [down(box.min[0]), bottom, down(box.min[2])], max: [down(box.max[0]) + 15, top, down(box.max[2]) + 15] };
}

// ----- Walls and faces -------------------------------------------------------

/** What part of a box a fill or replace changes. */
export type BoxPart = 'all' | 'walls' | 'faces';
export const PART_THICKNESS_MAX = 64;

/** The region of a box's part: the box itself, its four walls, or its six faces, `thickness` deep. */
export function partRegion(box: Box, part: BoxPart, thickness: number): RegionSpec {
  if (part === 'all') return { kind: 'box', from: box.min, to: box.max };
  return { kind: 'shell', from: box.min, to: box.max, faces: part === 'faces', thickness };
}

/** How many blocks a box's part holds. */
export function partVolume(box: Box, part: BoxPart, thickness: number): number {
  const size = [0, 1, 2].map((i) => box.max[i]! - box.min[i]! + 1);
  const all = size[0]! * size[1]! * size[2]!;
  if (part === 'all') return all;
  const inner = (i: number, cut: boolean) => (cut ? Math.max(0, size[i]! - 2 * thickness) : size[i]!);
  return all - inner(0, true) * inner(1, part === 'faces') * inner(2, true);
}

// ----- Shapes and lines ----------------------------------------------------

/** A shape as the inspector holds it: radii along x, y and z, height (or size), hollow. */
export interface ShapeSettings {
  kind: ShapeKind;
  /** x, y, z; a cylinder and cone use x and z, a pyramid none. */
  radius: Vec3;
  /** A cylinder's or cone's height, a pyramid's size; negative goes down. */
  levels: number;
  hollow: boolean;
}

export const DEFAULT_SHAPE: ShapeSettings = { kind: 'ellipsoid', radius: [4, 4, 4], levels: 6, hollow: false };
export const SHAPE_MAX = 512;
export const LINE_THICKNESS_MAX = 16;

export const SHAPE_NAMES: Record<ShapeKind, string> = { ellipsoid: 'Sphere', cylinder: 'Cylinder', cone: 'Cone', pyramid: 'Pyramid' };

/** The shape as the core takes it, placed at a block. */
export function shapeSpec(s: ShapeSettings, at: Vec3): ShapeSpec {
  const radii = s.kind === 'ellipsoid' ? [...s.radius] : s.kind === 'pyramid' ? [] : [s.radius[0], s.radius[2]];
  return { shape: s.kind, from: at, radii, levels: s.kind === 'ellipsoid' ? 1 : s.levels, hollow: s.hollow };
}

/** Why the shape cannot be made, or null. */
export function shapeProblem(s: ShapeSettings): string | null {
  const used = s.kind === 'ellipsoid' ? s.radius : s.kind === 'pyramid' ? [] : [s.radius[0], s.radius[2]];
  if (used.some((r) => !Number.isFinite(r) || r < 0 || r > SHAPE_MAX)) return `A radius is 0 to ${SHAPE_MAX}.`;
  if (s.kind !== 'ellipsoid' && (!Number.isInteger(s.levels) || s.levels === 0 || Math.abs(s.levels) > SHAPE_MAX)) {
    return `The ${s.kind === 'pyramid' ? 'size' : 'height'} is 1 to ${SHAPE_MAX}, or negative to go down.`;
  }
  return null;
}

/** A short pattern name for the history: one block, or each with its share. */
function patternName(rows: readonly PatternRow[]): string {
  const entries = patternEntries(rows);
  const short = (b: string) => b.replace(/^minecraft:/, '');
  const p = shares(rows.filter((r) => r.block.trim() !== ''));
  return entries.length === 1 ? short(entries[0]!.block) : entries.map((e, i) => `${p[i]}% ${short(e.block)}`).join(', ');
}

/** The history's name of a shape: "Hollow sphere of glass, radius 5". */
export function shapeName(s: ShapeSettings, rows: readonly PatternRow[]): string {
  const name = SHAPE_NAMES[s.kind];
  const what = s.hollow ? `Hollow ${name.toLowerCase()}` : name;
  const r = s.radius;
  const measures =
    s.kind === 'pyramid'
      ? `size ${s.levels}`
      : s.kind === 'ellipsoid'
        ? r[0] === r[1] && r[1] === r[2]
          ? `radius ${r[0]}`
          : `radii ${r.join(' ')}`
        : `${r[0] === r[2] ? `radius ${r[0]}` : `radii ${r[0]} ${r[2]}`}, height ${s.levels}`;
  return `${what} of ${patternName(rows)}, ${measures}`;
}

export function shapeOperation(dimension: Dimension, at: Vec3, s: ShapeSettings, rows: readonly PatternRow[], mask: string): EditOperation {
  return {
    name: shapeName(s, rows),
    dimension,
    from: at,
    to: at,
    pattern: patternEntries(rows),
    mask: maskList(mask),
    region: { kind: 'shape', ...shapeSpec(s, at) },
  };
}

/** A line through the points clicked, `thickness` the radius around it (0 for one block). */
export function lineOperation(dimension: Dimension, points: readonly Vec3[], thickness: number, rows: readonly PatternRow[], mask: string, curved = false, hollow = false): EditOperation {
  const segments = points.length - 1;
  return {
    name: `${curved ? 'Curve' : 'Line'} of ${patternName(rows)}${segments > 1 && !curved ? `, ${segments} segments` : ''}${thickness > 0 ? `, ${thickness} thick${hollow ? ', hollow' : ''}` : ''}`,
    dimension,
    from: points[0]!,
    to: points[points.length - 1]!,
    pattern: patternEntries(rows),
    mask: maskList(mask),
    region: { kind: 'line', points: [...points], radius: thickness, ...(curved ? { curved: true } : {}), ...(hollow && thickness > 0 ? { hollow: true } : {}) },
  };
}

/** The line with one more point at a clicked block; a click on the last point adds none. */
export function lineAdd(points: readonly Vec3[], block: Vec3): Vec3[] {
  const last = points[points.length - 1];
  if (last && last.every((v, i) => v === block[i])) return [...points];
  return [...points, block];
}

// ----- Overlay ---------------------------------------------------------------

export const LAYERS_MAX = 64;

/** Layers of the pattern on the surface; `on` names the surface blocks to cover, empty for any. */
export function overlayOperation(dimension: Dimension, region: RegionSpec, rows: readonly PatternRow[], layers: number, on: string): OverlayOperation {
  const mask = maskList(on);
  const what = patternName(rows);
  const where = mask ? ` on ${maskLabel(on)}` : '';
  return { name: `Overlay ${layers === 1 ? what : `${layers} layers of ${what}`}${where}`, dimension, region, pattern: patternEntries(rows), layers, mask };
}

// ----- Hollow and naturalize -----------------------------------------------

export const THICKNESS_MAX = 32;

/** Hollowing: a shell `thickness` thick stays; `inside` names what the rest becomes, empty for air. */
export function hollowOperation(dimension: Dimension, region: RegionSpec, thickness: number, inside: string): TerrainOperation {
  const blocks = maskItems(inside);
  const what = blocks.length > 0 ? blocks.map((b) => b.replace(/^minecraft:/, '')).join(', ') : 'air';
  return {
    name: `Hollow${thickness > 1 ? `, ${thickness} thick` : ''}${blocks.length > 0 ? `, filled with ${what}` : ''}`,
    dimension,
    region,
    kind: 'hollow',
    thickness,
    pattern: blocks.map((block) => ({ block, weight: 1 })),
  };
}

/** Naturalizing: grass, three of dirt, then stone in each column. */
export function naturalizeOperation(dimension: Dimension, region: RegionSpec): TerrainOperation {
  return { name: 'Naturalize', dimension, region, kind: 'naturalize', thickness: 1, pattern: [] };
}

/** Draining fluids to air (`waterlogged`: blocks that hold water dry too), or settling flowing ones into sources. */
export function fluidsOperation(dimension: Dimension, region: RegionSpec, action: 'drain' | 'settle', fluids: FluidChoice): TerrainOperation {
  const waterlogged = action === 'drain' && fluids.water && fluids.waterlogged;
  const parts = [fluids.water && 'water', fluids.lava && 'lava', waterlogged && 'waterlogged blocks'].filter((p): p is string => typeof p === 'string');
  const what = parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}` : parts[0] ?? '';
  return { name: `${action === 'drain' ? 'Drain' : 'Settle'} ${what}`, dimension, region, kind: action, thickness: 1, pattern: [], fluids: { water: fluids.water, lava: fluids.lava, waterlogged } };
}

/** Deleting every chunk the region reaches. */
export function deleteChunksOperation(dimension: Dimension, region: RegionSpec): TerrainOperation {
  return { name: 'Delete chunks', dimension, region, kind: 'delete', thickness: 1, pattern: [] };
}

/** Pruning: every chunk of the dimension the region does not reach, and with `minutes`, that players spent less time in. */
export function pruneOperation(dimension: Dimension, region: RegionSpec, minutes: number): TerrainOperation {
  return {
    name: minutes > 0 ? `Prune chunks, keeping those played ${minutes} min` : 'Prune chunks',
    dimension,
    region,
    kind: 'prune',
    thickness: 1,
    pattern: [],
    ...(minutes > 0 ? { inhabitedMinutes: minutes } : {}),
  };
}

/** The whole chunks a box reaches, from `bottom` to `top`: what deleting them takes. */
export function chunksBox(box: Box, bottom: number, top: number): Box {
  const down = (v: number) => Math.floor(v / 16) * 16;
  return { min: [down(box.min[0]), bottom, down(box.min[2])], max: [down(box.max[0]) + 15, top, down(box.max[2]) + 15] };
}

/** How many chunks a box reaches. */
export function chunkCount(box: Box): number {
  const chunks = (a: number, b: number) => Math.floor(b / 16) - Math.floor(a / 16) + 1;
  return chunks(box.min[0], box.max[0]) * chunks(box.min[2], box.max[2]);
}

// ----- Move ------------------------------------------------------------------

/** The box moved `by` blocks. */
export function movedBox(box: Box, by: Vec3): Box {
  return { min: box.min.map((v, i) => v + by[i]!) as Vec3, max: box.max.map((v, i) => v + by[i]!) as Vec3 };
}

/** A move of the region `by` blocks; `leave` names what it leaves behind, empty for air. */
export function moveOperation(dimension: Dimension, region: RegionSpec, by: Vec3, includeAir: boolean, leave: string, biomes = false): MoveOperation {
  const behind = maskItems(leave);
  return {
    name: `Move by ${by.join(' ')}${behind.length > 0 ? `, leaving ${behind.map((b) => b.replace(/^minecraft:/, '')).join(', ')}` : ''}`,
    dimension,
    region,
    by: [...by],
    includeAir,
    biomes,
    leave: behind.map((block) => ({ block, weight: 1 })),
  };
}

/** Why the move cannot run, or null. */
export function moveProblem(by: Vec3): string | null {
  return by.every((v) => v === 0) ? 'Say how far to move: X, Y or Z.' : null;
}

/**
 * The region a selection becomes once moved `by`, for it to follow the
 * blocks; the wand's selection is kept by the core and does not move, and
 * several selections move one by one.
 */
export function movedRegion(region: RegionSpec, by: Vec3): RegionSpec | null {
  const add = (p: readonly number[]) => p.map((v, i) => v + by[i]!) as Vec3;
  switch (region.kind) {
    case 'box':
      return { ...region, from: add(region.from), to: add(region.to) };
    case 'prism':
      return { ...region, points: region.points.map(([x, z]) => [x + by[0], z + by[2]] as [number, number]), minY: region.minY + by[1], maxY: region.maxY + by[1] };
    case 'inscribed':
      return { ...region, from: add(region.from), to: add(region.to) };
    case 'convex':
      return { ...region, points: region.points.map(add) };
    default:
      return null;
  }
}
