/**
 * Cubit's mark: a grass block cut open at its front top corner, dirt under
 * the grass and stone from half way down, drawn as pixels in two styles of
 * one shape:
 *
 * - `textured` (P2 on the logo board) for large sizes: Cubit's own seeded
 *   pixel textures, not the game's.
 * - `flat` (P7) for 16 to 32 px: one colour per material and side, the
 *   same outline, so it stays sharp when small.
 *
 * One rule draws every side, outside or on the cut's walls: the grass
 * hangs down a jagged edge of 2 to 5 pixels from the block's top
 * (`grassDepth`), dirt below, stone from half way. That keeps the cut
 * reading as one block cut open.
 *
 * Coordinates: x right-down, z left-down, y up, the block from 0 to 1;
 * the projection is isometric and fills `MARK_VIEWBOX`.
 */

/** Texture pixels per block edge. */
const R = 16;
const HALF = R / 2;
/** The outline under everything. */
const OUTLINE = '#0c100b';

/** The SVG view box the mark fills, square, with room for its outline. */
export const MARK_VIEWBOX = '11 11 78 78';

export type MarkStyle = 'flat' | 'textured';

/** One run of same-coloured texture pixels in a face's own grid. */
export interface MarkRun {
  x: number;
  y: number;
  width: number;
  fill: string;
}

/** A face: its texture pixels, mapped onto the mark by an SVG matrix. */
export interface MarkFace {
  kind: 'top' | 'floor' | 'left' | 'right' | 'cutLeft' | 'cutRight';
  matrix: readonly [number, number, number, number, number, number];
  runs: MarkRun[];
}

export interface MarkDrawing {
  /** The block's silhouette, filled and stroked dark under the faces. */
  outline: { points: string; fill: string; strokeWidth: number };
  faces: MarkFace[];
}

// ---- colours ------------------------------------------------------------

const hex = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const toHex = (c: number[]) => '#' + c.map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0')).join('');
/** The colour darkened by `f`, as a side turned from the light is. */
const shade = (h: string, f: number) => toHex(hex(h).map((v) => v * f));

/** A repeatable number from 0 to 1 for the given integers: the same pixels on every draw. */
function hash(...n: number[]): number {
  let h = 2166136261;
  for (const v of n) {
    h ^= v + 0x9e3779b9 + (h << 6) + (h >>> 2);
    h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
  }
  h = Math.imul(h ^ (h >>> 13), 3266489909) >>> 0;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}
const pick = (list: readonly string[], r: number) => list[Math.min(list.length - 1, Math.floor(r * list.length))]!;

const GRASS_TOP = ['#4f9a31', '#5fae3a', '#5fae3a', '#6cbd42', '#6cbd42', '#79c94b', '#8ad455'];
const GRASS_EDGE = ['#4c932c', '#5ba636', '#5ba636', '#6cb842'];
const DIRT = ['#6d4226', '#7a4d2b', '#7a4d2b', '#8b5a34', '#8b5a34', '#9a6840'];
const PEBBLE = ['#8a8a8a', '#a0a0a0'];
const STONE = ['#6e7173', '#7b7e80', '#7b7e80', '#8a8d8f', '#8a8d8f', '#999c9e'];

/** The flat style's one colour per material. */
const FLAT = { grassTop: '#6cbd42', grassEdge: '#5ba636', dirt: '#8b5a34', stone: '#8a8d8f' } as const;

/** Light on each side: the top in full, the left a little darker, the right more, the cut's walls in shadow. */
const LIGHT = { top: 1, floor: 0.86, left: 0.84, right: 0.68, cutLeft: 0.6, cutRight: 0.5 } as const;

/** How far the grass hangs down a side at column `u`, in texture pixels: 2 to 5, the same rule on every side. */
export function grassDepth(u: number): number {
  return 2 + Math.floor(hash(u, 7) * 3) + (hash(u, 11) > 0.8 ? 1 : 0);
}

type Material = 'grass' | 'dirt' | 'stone';

/** What a side shows at column `u`, `depth` pixels below the block's top. */
export function sideMaterial(u: number, depth: number): Material {
  if (depth < grassDepth(u)) return 'grass';
  return depth >= HALF ? 'stone' : 'dirt';
}

function sideColour(style: MarkStyle, u: number, depth: number): string {
  const m = sideMaterial(u, depth);
  if (style === 'flat') return m === 'grass' ? FLAT.grassEdge : m === 'stone' ? FLAT.stone : FLAT.dirt;
  const r = hash(u, depth, 3);
  if (m === 'grass') return pick(GRASS_EDGE, r);
  if (m === 'stone') return pick(STONE, r);
  return hash(u, depth, 8) > 0.95 ? pick(PEBBLE, r) : pick(DIRT, r);
}

const topColour = (style: MarkStyle, u: number, v: number) =>
  style === 'flat' ? FLAT.grassTop : pick(GRASS_TOP, hash(u >> (hash(u, v, 3) > 0.5 ? 1 : 0), v, 3));
const floorColour = (style: MarkStyle, u: number, v: number) => (style === 'flat' ? FLAT.stone : pick(STONE, hash(u, v, 3)));

// ---- projection -----------------------------------------------------------

const CX = 50;
const TOP = 14;
const EDGE = 36;
const COS = 0.8660254;
type P3 = readonly [number, number, number];
const project = ([x, y, z]: P3): [number, number] => [CX + (x - z) * EDGE * COS, TOP + (x + z) * EDGE * 0.5 + (1 - y) * EDGE];
const round = (n: number) => Math.round(n * 1000) / 1000;

/**
 * A face of texture pixels: `place(u, v)` gives the block-space point of
 * pixel corner (u, v); pixels where `colour` gives null are left out.
 */
function face(kind: MarkFace['kind'], place: (u: number, v: number) => P3, u0: number, u1: number, v0: number, v1: number, colour: (u: number, v: number) => string | null): MarkFace {
  const o = project(place(0, 0));
  const pu = project(place(1, 0));
  const pv = project(place(0, 1));
  const matrix = [pu[0] - o[0], pu[1] - o[1], pv[0] - o[0], pv[1] - o[1], o[0], o[1]].map(round) as unknown as MarkFace['matrix'];
  const runs: MarkRun[] = [];
  for (let v = v0; v < v1; v++) {
    let run: MarkRun | null = null;
    for (let u = u0; u < u1; u++) {
      const c = colour(u, v);
      if (run && c === run.fill) {
        run.width += 1;
        continue;
      }
      if (run) runs.push(run);
      run = c === null ? null : { x: u, y: v, width: 1, fill: c };
    }
    if (run) runs.push(run);
  }
  return { kind, matrix, runs };
}

function drawing(style: MarkStyle): MarkDrawing {
  const lit = (kind: keyof typeof LIGHT, c: string) => (LIGHT[kind] === 1 ? c : shade(c, LIGHT[kind]));
  // Different columns on each side, so the edges do not repeat; the same rule on all of them.
  const side = (kind: 'left' | 'right' | 'cutLeft' | 'cutRight', offset: number) => (u: number, v: number) => lit(kind, sideColour(style, u + offset, v));
  const outer = (u: number, v: number) => u >= HALF && v < HALF;
  const faces = [
    face('top', (u, v) => [u / R, 1, v / R], 0, R, 0, R, (u, v) => (u >= HALF && v >= HALF ? null : topColour(style, u, v))),
    face('floor', (u, v) => [u / R, 0.5, v / R], HALF, R, HALF, R, (u, v) => lit('floor', floorColour(style, u, v))),
    face('left', (u, v) => [u / R, 1 - v / R, 1], 0, R, 0, R, (u, v) => (outer(u, v) ? null : side('left', 0)(u, v))),
    face('right', (u, v) => [1, 1 - v / R, u / R], 0, R, 0, R, (u, v) => (outer(u, v) ? null : side('right', 40)(u, v))),
    face('cutLeft', (u, v) => [u / R, 1 - v / R, 0.5], HALF, R, 0, HALF, side('cutLeft', 80)),
    face('cutRight', (u, v) => [0.5, 1 - v / R, u / R], HALF, R, 0, HALF, side('cutRight', 120)),
  ];
  const hull: P3[] = [[0, 1, 0], [1, 1, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1], [0, 1, 1]];
  return { outline: { points: hull.map((p) => project(p).map(round).join(',')).join(' '), fill: OUTLINE, strokeWidth: 4 }, faces };
}

const cache = new Map<MarkStyle, MarkDrawing>();

/** The mark in a style, computed once. */
export function markDrawing(style: MarkStyle): MarkDrawing {
  let d = cache.get(style);
  if (!d) {
    d = drawing(style);
    cache.set(style, d);
  }
  return d;
}

/** The style for a size in pixels: textured from 40 px, where its pixels can be seen. */
export function markStyleFor(size: number): MarkStyle {
  return size >= 40 ? 'textured' : 'flat';
}

/**
 * The mark as SVG markup inside an `<svg viewBox=MARK_VIEWBOX>`. Pixel runs
 * overlap their neighbours a little so no seam shows where faces are
 * drawn at small sizes.
 */
export function markSvg(style: MarkStyle): string {
  const kept = svgCache.get(style);
  if (kept) return kept;
  const d = markDrawing(style);
  const o = d.outline;
  let s = `<polygon points="${o.points}" fill="${o.fill}" stroke="${o.fill}" stroke-width="${o.strokeWidth}" stroke-linejoin="round"/>`;
  for (const f of d.faces) {
    s += `<g transform="matrix(${f.matrix.join(' ')})">`;
    for (const r of f.runs) s += `<rect x="${r.x}" y="${r.y}" width="${r.width + 0.3}" height="1.3" fill="${r.fill}"/>`;
    s += '</g>';
  }
  svgCache.set(style, s);
  return s;
}

const svgCache = new Map<MarkStyle, string>();
