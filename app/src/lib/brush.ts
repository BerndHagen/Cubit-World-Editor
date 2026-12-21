/**
 * Painting with the pencil and the brush: a drag through the view is one
 * stroke, and a stroke is one operation on the blocks the tip passes over.
 * The pencil is the smallest brush, one block wide.
 */
import type { BrushOperation, BrushShape, Dimension, EditOperation, RegionSpec, SmoothOperation, TerrainBrush } from '../shared/api';
import { patternEntries, maskList, operationName, type Box, type PatternRow, type Vec3 } from './edit.ts';
import { passes, smoothOperation } from './selection.ts';

/**
 * What a stroke does: set blocks to the pattern, even out the ground, set
 * the biome; shape the ground as WorldEdit's brushes do (erode, dilate,
 * morph, raise, lower, gravity); cover it (snow, splatter, extinguish); or,
 * once per click, stamp a heightmap or the copy.
 */
export type BrushAction = 'paint' | 'smooth' | 'biome' | 'erode' | 'dilate' | 'morph' | 'raise' | 'lower' | 'gravity' | 'snow' | 'thaw' | 'green' | 'flora' | 'forest' | 'tree' | 'features' | 'feature' | 'flood' | 'splatter' | 'extinguish' | 'heightmap' | 'clipboard';

/** The actions in the order the panel lists them, grouped, each with a line on what it does. */
export const BRUSH_ACTIONS: [string, [BrushAction, string, string][]][] = [
  [
    'Blocks',
    [
      ['paint', 'Paint', 'Sets the blocks under the tip to the pattern'],
      ['flood', 'Flood fill', 'Sets the block clicked and every one of its kind joined to it to the pattern, as far as the radius: WorldEdit\'s flood fill'],
      ['splatter', 'Splatter', 'Sets the pattern by chance, surely at the stroke, rarer away from it'],
      ['extinguish', 'Extinguish', 'Takes fire out under the tip'],
      ['clipboard', 'Stamp the copy', 'Pastes the copy, turned as in Paste, at each click'],
    ],
  ],
  [
    'Ground',
    [
      ['smooth', 'Smooth', 'Evens out the ground under the tip'],
      ['erode', 'Erode', 'Wears away what sticks out: WorldEdit\'s erode'],
      ['dilate', 'Dilate', 'Fills in what dips: WorldEdit\'s dilate'],
      ['morph', 'Morph', 'Erode, then dilate, with your own numbers'],
      ['raise', 'Raise', 'Lifts every block under the tip by one'],
      ['lower', 'Lower', 'Sinks every block under the tip by one'],
      ['gravity', 'Gravity', 'Drops what floats onto what is below it'],
      ['heightmap', 'Heightmap', 'Raises or cuts the ground by a grey picture, at each click'],
    ],
  ],
  [
    'Cover',
    [
      ['snow', 'Snow', 'A layer of snow where the game lets it lie; still water freezes'],
      ['thaw', 'Thaw', 'The top snow melts and ice turns to water: WorldEdit\'s thaw'],
      ['green', 'Green', 'The top dirt turns to grass: WorldEdit\'s green'],
      ['flora', 'Flora', 'Grass and flowers on grass blocks, dead bushes and cacti on sand: WorldEdit\'s flora'],
      ['biome', 'Biome', 'Sets the biome of the cells under the tip'],
    ],
  ],
  [
    'Trees',
    [
      ['forest', 'Forest', 'Trees on the ground under the tip, grown as the game grows them: WorldEdit\'s forest'],
      ['tree', 'One tree', 'A tree at each click, on any ground with room for it'],
    ],
  ],
  [
    'Features',
    [
      ['features', 'Features', 'The game\'s natural features scattered under the tip: boulders, ore veins, geodes, coral and more, each where it belongs'],
      ['feature', 'One feature', 'A natural feature at each click'],
    ],
  ],
];

/** The actions that work out a terrain brush in the core. */
export const TERRAIN_ACTIONS: readonly BrushAction[] = ['erode', 'dilate', 'morph', 'raise', 'lower', 'gravity', 'snow', 'thaw', 'green', 'flora', 'forest', 'features', 'splatter', 'heightmap'];

/** A grey picture for the heightmap brush. */
export interface HeightmapPicture {
  name: string;
  width: number;
  height: number;
  /** Brightness 0 to 255, row by row. */
  grey: Uint8Array;
}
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
  /** Morph: faces needed and passes, eroding then dilating; WorldEdit's defaults 3, 1, 3, 1. */
  erodeFaces: number;
  erodePasses: number;
  dilateFaces: number;
  dilatePasses: number;
  /** Snow: a layer more on snow already there. */
  stack: boolean;
  /** Green: coarse dirt turns to grass too. */
  coarse: boolean;
  /** Flora: the share of columns that get a plant, in percent; WorldEdit's default 5. */
  density: number;
  /** Forest and one tree: the kinds, each as likely as the next. */
  trees: string[];
  /** Forest: the share of columns a tree is tried at, in percent; WorldEdit's default 5. */
  treeDensity: number;
  /** Forest: another number, other trees. */
  treeSeed: number;
  /** Features and one feature: the kinds, each as likely as the next. */
  features: string[];
  /** Features: the share of columns one is tried at, in percent. */
  featureDensity: number;
  /** Features: another number, other features. */
  featureSeed: number;
  /** Splatter: how fast the chance falls away from the stroke, 0 (not at all) to 10. */
  decay: number;
  /** Heightmap: blocks of height for white, cutting instead of raising, never above (or below) the block clicked. */
  intensity: number;
  erase: boolean;
  flatten: boolean;
}

export const DEFAULT_BRUSH: BrushSettings = {
  shape: 'sphere',
  radius: 3,
  height: 5,
  action: 'paint',
  place: 'on',
  passes: 2,
  erodeFaces: 3,
  erodePasses: 1,
  dilateFaces: 3,
  dilatePasses: 1,
  stack: false,
  coarse: false,
  density: 5,
  trees: ['oak'],
  treeDensity: 5,
  treeSeed: 0,
  features: ['boulder'],
  featureDensity: 1,
  featureSeed: 0,
  decay: 1,
  intensity: 5,
  erase: false,
  flatten: false,
};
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
  const masked = maskList(mask);
  const what = operationName(masked ? 'replace' : 'fill', rows, mask).replace(/^Fill with /, '');
  return {
    name: `${tipName(s, pencil)}: ${what}`,
    dimension,
    from: bounds.min,
    to: bounds.max,
    pattern: patternEntries(rows),
    mask: masked,
    region: strokeRegion(points, s, pencil),
  };
}

const ACTION_NAMES: Partial<Record<BrushAction, string>> = {
  erode: 'Erode',
  dilate: 'Dilate',
  morph: 'Morph',
  raise: 'Raise',
  lower: 'Lower',
  gravity: 'Gravity',
  snow: 'Snow',
  thaw: 'Thaw',
  green: 'Green',
  flora: 'Flora',
  forest: 'Forest',
  features: 'Features',
  splatter: 'Splatter',
};

/**
 * What a terrain action sets on top of its name and region: its kind (erode
 * and dilate are WorldEdit's presets of morph, 2, 1, 5, 1 and 5, 1, 2, 1)
 * and its options, with a word for the name where an option shows.
 */
function terrainKind(action: BrushAction, s: BrushSettings): { kind: TerrainBrush; options: Partial<BrushOperation>; note: string } {
  if (action === 'erode') return { kind: 'morph', options: { erodeFaces: 2, erodePasses: 1, dilateFaces: 5, dilatePasses: 1 }, note: '' };
  if (action === 'dilate') return { kind: 'morph', options: { erodeFaces: 5, erodePasses: 1, dilateFaces: 2, dilatePasses: 1 }, note: '' };
  if (action === 'morph') return { kind: 'morph', options: { erodeFaces: s.erodeFaces, erodePasses: s.erodePasses, dilateFaces: s.dilateFaces, dilatePasses: s.dilatePasses }, note: '' };
  if (action === 'snow') return { kind: 'snow', options: { stack: s.stack }, note: s.stack ? ', stacked' : '' };
  if (action === 'green') return { kind: 'green', options: { coarse: s.coarse }, note: s.coarse ? ', coarse dirt too' : '' };
  if (action === 'flora') return { kind: 'flora', options: { density: s.density }, note: `, ${s.density}%` };
  if (action === 'forest') return { kind: 'forest', options: { trees: [...s.trees], density: s.treeDensity, seed: s.treeSeed }, note: ` of ${treesNamed(s.trees)}, ${s.treeDensity}%` };
  if (action === 'features') return { kind: 'features', options: { features: [...s.features], density: s.featureDensity, seed: s.featureSeed }, note: `: ${treesNamed(s.features)}, ${s.featureDensity}%` };
  return { kind: action as TerrainBrush, options: {}, note: '' };
}

/**
 * A terrain stroke: the brush over the region the tip went through.
 * A splatter's `seed` makes its preview and its result the same.
 */
export function terrainStroke(dimension: Dimension, points: readonly Vec3[], s: BrushSettings, rows: readonly PatternRow[], seed: number): BrushOperation {
  const { kind, options, note } = terrainKind(s.action, s);
  const base: BrushOperation = { name: `${ACTION_NAMES[s.action] ?? s.action}, ${tipName(s, false).replace(/^Brush, /, 'brush ')}${note}`, dimension, region: strokeRegion(points, s, false), kind, ...options };
  if (kind === 'splatter') {
    return { ...base, pattern: patternEntries(rows), decay: s.decay, seed, points: points.map((p) => [...p] as Vec3), radius: s.radius };
  }
  return base;
}

/** The terrain actions that work on a whole selection: those not tied to a stroke's line (splatter) or a stamped point (heightmap). */
export const SELECTION_TERRAIN: readonly BrushAction[] = ['erode', 'dilate', 'morph', 'raise', 'lower', 'gravity', 'snow', 'thaw', 'green', 'flora', 'forest', 'features'];

/** What each terrain action does to a whole selection, as the Terrain mode says it. */
export const SELECTION_TERRAIN_DETAIL: Readonly<Partial<Record<BrushAction, string>>> = {
  erode: "Wears away what sticks out of the selection's ground: WorldEdit's erode",
  dilate: "Fills in what dips into the selection's ground: WorldEdit's dilate",
  morph: 'Erodes, then dilates, with your own numbers',
  raise: 'Lifts every block of the selection by one',
  lower: 'Sinks every block of the selection by one',
  gravity: 'Drops what floats in the selection onto what is below it',
  snow: 'Lays snow on the ground of each column where the game lets it lie; still water freezes',
  thaw: 'Melts the top snow of each column and turns its top ice to water: WorldEdit\'s thaw',
  green: 'Turns the top dirt of each column to grass: WorldEdit\'s green',
  flora: 'Plants grass and flowers on grass blocks, dead bushes and cacti on sand: WorldEdit\'s flora',
  forest: 'Grows trees on the selection\'s ground as the game grows them, crowns reaching beyond it: WorldEdit\'s forest',
  features: 'Scatters the game\'s natural features through the selection, each where it belongs: on the ground, in the rock, under water or a roof',
};

/** A terrain action over a whole selection, with the brush's settings for its options. */
export function selectionTerrainOperation(dimension: Dimension, region: RegionSpec, action: BrushAction, s: BrushSettings): BrushOperation {
  const { kind, options, note } = terrainKind(action, s);
  return { name: `${ACTION_NAMES[action] ?? action}, the selection${note}`, dimension, region, kind, ...options };
}

/**
 * A heightmap stamped at a block: the picture over the square of the tip's
 * radius around it, every column from the world's bottom to its top.
 */
export function heightmapStamp(dimension: Dimension, at: Vec3, s: BrushSettings, picture: HeightmapPicture, range: [number, number]): BrushOperation {
  const size = Math.max(1, Math.ceil(s.radius));
  return {
    name: `Heightmap ${picture.name}, ${s.erase ? 'cut' : 'raised'} ${s.intensity}${s.flatten ? ', flat' : ''}, ${size * 2 + 1} wide`,
    dimension,
    region: { kind: 'box', from: [at[0] - size, range[0], at[2] - size], to: [at[0] + size, range[1], at[2] + size] },
    kind: 'heightmap',
    grey: picture.grey,
    width: picture.width,
    height: picture.height,
    intensity: s.intensity,
    erase: s.erase,
    flatten: s.flatten,
    centre: [...at],
    size,
  };
}

/** The kinds in a step's name: `oak`, `oak and birch` (or with `or`), or how many. */
export const treesNamed = (trees: readonly string[], between = 'and'): string => {
  const names = trees.map((t) => t.replace(/_/g, ' '));
  return names.length <= 2 ? names.join(` ${between} `) : `${names.length} kinds`;
};

/** One tree at a block: on it, or where a plant stands on the ground there. */
export function treeAt(dimension: Dimension, at: Vec3, s: BrushSettings, seed: number): BrushOperation {
  return { name: `Tree: ${treesNamed(s.trees, 'or')} at ${at.join(' ')}`, dimension, region: { kind: 'box', from: [...at], to: [...at] }, kind: 'tree', trees: [...s.trees], seed };
}

/** One natural feature at a block: on it, in it for a vein or a geode, below it for glowstone. */
export function featureAt(dimension: Dimension, at: Vec3, s: BrushSettings, seed: number): BrushOperation {
  return { name: `Feature: ${treesNamed(s.features, 'or')} at ${at.join(' ')}`, dimension, region: { kind: 'box', from: [...at], to: [...at] }, kind: 'feature', features: [...s.features], seed };
}

/** The block clicked and those of its kind joined to it, as far as the tip's radius, set to the pattern. */
export function floodAt(dimension: Dimension, at: Vec3, s: BrushSettings, rows: readonly PatternRow[]): BrushOperation {
  return { name: `Flood fill at ${at.join(' ')}: ${operationName('fill', rows, '').replace(/^Fill with /, '')}`, dimension, region: { kind: 'box', from: [...at], to: [...at] }, kind: 'flood', pattern: patternEntries(rows), radius: s.radius };
}

/** Extinguishing: air where there is fire under the tip, as WorldEdit's extinguish brush. */
export function extinguishStroke(dimension: Dimension, points: readonly Vec3[], s: BrushSettings): EditOperation {
  const bounds = strokeBounds(points, s, false);
  return {
    name: `Extinguish, ${tipName(s, false).replace(/^Brush, /, 'brush ')}`,
    dimension,
    from: bounds.min,
    to: bounds.max,
    pattern: [{ block: 'minecraft:air', weight: 1 }],
    mask: ['minecraft:fire', 'minecraft:soul_fire'],
    region: strokeRegion(points, s, false),
  };
}

/** The lowest corner for a copy stamped at a block: centred across, standing on the block. */
export function stampCorner(at: Vec3, size: Vec3, quarters: number): Vec3 {
  const [sx, sz] = quarters % 2 === 0 ? [size[0], size[2]] : [size[2], size[0]];
  return [at[0] - Math.floor(sx / 2), at[1], at[2] - Math.floor(sz / 2)];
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

/**
 * The blocks a stroke covers so far, as the core's brush region takes
 * them: every block whose centre is within the tip's reach of a segment
 * between two of the stroke's points (one point alone: of that point). Grown
 * a segment at a time, so a long stroke costs no more per point than a short one.
 */
export class StrokeCover {
  readonly keys = new Set<string>();
  readonly blocks: Vec3[] = [];
  private last: Vec3 | null = null;
  private readonly s: BrushSettings;
  private readonly pencil: boolean;

  constructor(s: BrushSettings, pencil: boolean) {
    this.s = s;
    this.pencil = pencil;
  }

  /** Adds the stroke's next point, and the segment from the one before it. */
  add(p: Vec3): void {
    const a = this.last ?? p;
    this.last = p;
    const radius = this.pencil ? 0.5 : this.s.radius;
    const shape = this.pencil ? 'sphere' : this.s.shape;
    const r = Math.ceil(radius);
    const ry = shape === 'cylinder' ? Math.floor(this.s.height / 2) : r;
    const reach = [r, ry, r];
    const lo = [0, 1, 2].map((i) => Math.min(a[i]!, p[i]!) - reach[i]!);
    const hi = [0, 1, 2].map((i) => Math.max(a[i]!, p[i]!) + reach[i]!);
    const ca: Vec3 = [a[0] + 0.5, a[1] + 0.5, a[2] + 0.5];
    const ab: Vec3 = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    const len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    for (let x = lo[0]!; x <= hi[0]!; x++) {
      for (let y = lo[1]!; y <= hi[1]!; y++) {
        for (let z = lo[2]!; z <= hi[2]!; z++) {
          const key = `${x},${y},${z}`;
          if (this.keys.has(key)) continue;
          // The segment's point nearest the block's centre, as the core finds it.
          const c = [x + 0.5, y + 0.5, z + 0.5];
          const t = len2 === 0 ? 0 : Math.min(1, Math.max(0, ((c[0]! - ca[0]) * ab[0] + (c[1]! - ca[1]) * ab[1] + (c[2]! - ca[2]) * ab[2]) / len2));
          const d = [0, 1, 2].map((i) => c[i]! - (ca[i]! + ab[i]! * t));
          const inside =
            shape === 'sphere'
              ? d[0]! * d[0]! + d[1]! * d[1]! + d[2]! * d[2]! <= radius * radius + 1e-9
              : shape === 'cylinder'
                ? d[0]! * d[0]! + d[2]! * d[2]! <= radius * radius + 1e-9 && Math.abs(d[1]!) <= this.s.height / 2
                : d.every((v) => Math.abs(v) <= radius + 1e-9);
          if (inside) {
            this.keys.add(key);
            this.blocks.push([x, y, z]);
          }
        }
      }
    }
  }
}

/** How far outlines stand off the faces they lie on, so the blocks' own faces do not hide them. */
const SURFACE_PAD = 0.01;

/**
 * The outer surface of a set of blocks as line segments: the edges of
 * every face that has no block of the set beyond it, each drawn a hair
 * outside its face. What a stroke will change, seen while it is drawn.
 */
export function surfaceLines(cover: StrokeCover): Vec3[] {
  const out: Vec3[] = [];
  const seen = new Set<string>();
  const faces: { n: Vec3; corners: Vec3[] }[] = [
    { n: [1, 0, 0], corners: [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]] },
    { n: [-1, 0, 0], corners: [[0, 0, 0], [0, 1, 0], [0, 1, 1], [0, 0, 1]] },
    { n: [0, 1, 0], corners: [[0, 1, 0], [1, 1, 0], [1, 1, 1], [0, 1, 1]] },
    { n: [0, -1, 0], corners: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]] },
    { n: [0, 0, 1], corners: [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]] },
    { n: [0, 0, -1], corners: [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]] },
  ];
  for (const b of cover.blocks) {
    for (const f of faces) {
      if (cover.keys.has(`${b[0] + f.n[0]},${b[1] + f.n[1]},${b[2] + f.n[2]}`)) continue;
      for (let i = 0; i < 4; i++) {
        const p = f.corners[i]!;
        const q = f.corners[(i + 1) % 4]!;
        const from: Vec3 = [b[0] + p[0] + f.n[0] * SURFACE_PAD, b[1] + p[1] + f.n[1] * SURFACE_PAD, b[2] + p[2] + f.n[2] * SURFACE_PAD];
        const to: Vec3 = [b[0] + q[0] + f.n[0] * SURFACE_PAD, b[1] + q[1] + f.n[1] * SURFACE_PAD, b[2] + q[2] + f.n[2] * SURFACE_PAD];
        // An edge two faces of one side share is drawn once.
        const key = from < to ? `${from}|${to}` : `${to}|${from}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push(from, to);
      }
    }
  }
  return out;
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
