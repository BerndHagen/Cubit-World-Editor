/**
 * Cubit's mark: a grass block cut open at its front top corner, dirt under
 * the grass and stone from half way down, drawn as pixels of one colour per
 * material and side, without an outline. In the cut stands a blue selection
 * box, as Cubit draws one round what it selects: its edges in the air and
 * its floor lit. One drawing for every size.
 *
 * One rule draws every side, outside or on the cut's walls: the grass
 * hangs down a jagged edge of 2 to 5 pixels from the block's top
 * (`grassDepth`), dirt below, stone from half way. That keeps the cut
 * reading as one block cut open.
 *
 * Each colour of a face is one path: the outline of its pixels traced
 * round, so no edge runs between two pixels of one colour (where a renderer
 * would show a seam) and nothing is drawn past the face's own edges.
 * Under the faces, a little inside the block's silhouette, plain fills (the
 * dirt's under the whole block, the stone's under its lower half) hide the
 * hairline seams where faces and colours meet, without showing round it.
 *
 * Coordinates: x right-down, z left-down, y up, the block from 0 to 1;
 * the projection is isometric and fills `MARK_VIEWBOX`.
 */

/** Texture pixels per block edge. */
const R = 16;
const HALF = R / 2;

/** The SVG view box the mark fills, square, with a unit of room round the block. */
export const MARK_VIEWBOX = '13 13 74 74';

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

/** The selection box in the cut: its lit floor and its edges, in view box units. */
export interface MarkSelection {
  floor: string;
  edges: [[number, number], [number, number]][];
}

export interface MarkDrawing {
  /** Fills under the faces, inside the block's silhouette, not stroked: the whole block, then its stone half. */
  underlay: { points: string; fill: string }[];
  /** The block's silhouette itself. */
  hull: string;
  faces: MarkFace[];
  selection: MarkSelection;
}

// ---- colours ------------------------------------------------------------

const hex = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const toHex = (c: number[]) => '#' + c.map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0')).join('');
/** The colour darkened by `f`, as a side turned from the light is. */
const shade = (h: string, f: number) => toHex(hex(h).map((v) => v * f));

/** A repeatable number from 0 to 1 for the given integers: the same edge on every draw. */
function hash(...n: number[]): number {
  let h = 2166136261;
  for (const v of n) {
    h ^= v + 0x9e3779b9 + (h << 6) + (h >>> 2);
    h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
  }
  h = Math.imul(h ^ (h >>> 13), 3266489909) >>> 0;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

/** One colour per material. */
const COLOUR = { grassTop: '#6cbd42', grassEdge: '#5ba636', dirt: '#8b5a34', stone: '#8a8d8f' } as const;
/** Under the faces: the dirt of the cut's walls, and under the stone a grey between its sides'. */
const UNDERLAY = { dirt: '#5a3b24', stone: '#6a6c6e' } as const;
/** The selection box: its edges, and its floor lit at `floorOpacity`; strong enough to read at 16 px. */
const SELECTION = { edge: '#7dbdff', edgeOpacity: 0.9, edgeWidth: 0.8, floor: '#5aa9ff', floorOpacity: 0.38 } as const;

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

function sideColour(u: number, depth: number): string {
  const m = sideMaterial(u, depth);
  return m === 'grass' ? COLOUR.grassEdge : m === 'stone' ? COLOUR.stone : COLOUR.dirt;
}

// ---- projection -----------------------------------------------------------

const CX = 50;
const TOP = 14;
const EDGE = 36;
const COS = 0.8660254;
type P3 = readonly [number, number, number];
const project = ([x, y, z]: P3): [number, number] => [CX + (x - z) * EDGE * COS, TOP + (x + z) * EDGE * 0.5 + (1 - y) * EDGE];
const round = (n: number) => Math.round(n * 10000) / 10000;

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

/** The silhouette moved `by` view box units towards its middle. */
function inset(points: [number, number][], by: number): [number, number][] {
  const [mx, my] = [CX, TOP + EDGE];
  return points.map(([x, y]) => {
    const d = Math.hypot(x - mx, y - my);
    // The middle itself (the cut's inner corner) stays.
    return d === 0 ? [x, y] : [x - ((x - mx) / d) * by, y - ((y - my) / d) * by];
  });
}

function drawing(): MarkDrawing {
  const lit = (kind: keyof typeof LIGHT, c: string) => (LIGHT[kind] === 1 ? c : shade(c, LIGHT[kind]));
  // Different columns on each side, so the edges do not repeat; the same rule on all of them.
  const side = (kind: 'left' | 'right' | 'cutLeft' | 'cutRight', offset: number) => (u: number, v: number) => lit(kind, sideColour(u + offset, v));
  const outer = (u: number, v: number) => u >= HALF && v < HALF;
  const faces = [
    face('top', (u, v) => [u / R, 1, v / R], 0, R, 0, R, (u, v) => (u >= HALF && v >= HALF ? null : COLOUR.grassTop)),
    face('floor', (u, v) => [u / R, 0.5, v / R], HALF, R, HALF, R, () => lit('floor', COLOUR.stone)),
    face('left', (u, v) => [u / R, 1 - v / R, 1], 0, R, 0, R, (u, v) => (outer(u, v) ? null : side('left', 0)(u, v))),
    face('right', (u, v) => [1, 1 - v / R, u / R], 0, R, 0, R, (u, v) => (outer(u, v) ? null : side('right', 40)(u, v))),
    face('cutLeft', (u, v) => [u / R, 1 - v / R, 0.5], HALF, R, 0, HALF, side('cutLeft', 80)),
    face('cutRight', (u, v) => [0.5, 1 - v / R, u / R], HALF, R, 0, HALF, side('cutRight', 120)),
  ];
  const hull = ([[0, 1, 0], [1, 1, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1], [0, 1, 1]] as P3[]).map(project);
  const text = (ps: [number, number][]) => ps.map((p) => p.map(round).join(',')).join(' ');
  // The stone: both sides' lower halves and the cut's floor.
  const stone = ([[1, 0.5, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1], [0, 0.5, 1], [0.5, 0.5, 1], [0.5, 0.5, 0.5], [1, 0.5, 0.5]] as P3[]).map(project);
  // The cut-out corner, x and z from 1/2 to 1, y from 1/2 to 1: its edges in the air, not those along the cut's walls.
  const corner: [P3, P3][] = [
    [[0.5, 1, 1], [1, 1, 1]],
    [[1, 1, 0.5], [1, 1, 1]],
    [[1, 0.5, 1], [1, 1, 1]],
    [[0.5, 1, 1], [0.5, 1, 0.5]],
    [[1, 1, 0.5], [0.5, 1, 0.5]],
    [[0.5, 1, 1], [0.5, 0.5, 1]],
    [[1, 1, 0.5], [1, 0.5, 0.5]],
    [[1, 0.5, 1], [0.5, 0.5, 1]],
    [[1, 0.5, 1], [1, 0.5, 0.5]],
  ];
  const at = (p: P3) => project(p).map(round) as [number, number];
  return {
    selection: {
      floor: text(([[0.5, 0.5, 0.5], [1, 0.5, 0.5], [1, 0.5, 1], [0.5, 0.5, 1]] as P3[]).map(project)),
      edges: corner.map(([a, b]) => [at(a), at(b)]),
    },
    underlay: [
      { points: text(inset(hull, 1.2)), fill: UNDERLAY.dirt },
      { points: text(inset(stone, 1.2)), fill: UNDERLAY.stone },
    ],
    hull: text(hull),
    faces,
  };
}

let made: MarkDrawing | null = null;

/** The mark, computed once. */
export function markDrawing(): MarkDrawing {
  made ??= drawing();
  return made;
}

/**
 * The outline of the pixels of `runs`, traced round: each pixel's sides
 * that no pixel of the set shares, linked into closed loops, clockwise
 * round the pixels (a hole the other way round), straight runs joined.
 */
export function tracePixels(runs: readonly MarkRun[]): string {
  const filled = new Set<string>();
  for (const r of runs) for (let u = r.x; u < r.x + r.width; u++) filled.add(`${u},${r.y}`);
  const has = (u: number, v: number) => filled.has(`${u},${v}`);
  // Outgoing sides by their start: a pixel's top left to right, right down, bottom right to left, left up.
  const next = new Map<string, [number, number][]>();
  const add = (a: [number, number], b: [number, number]) => {
    const k = `${a[0]},${a[1]}`;
    next.set(k, [...(next.get(k) ?? []), b]);
  };
  for (const key of filled) {
    const [u, v] = key.split(',').map(Number) as [number, number];
    if (!has(u, v - 1)) add([u, v], [u + 1, v]);
    if (!has(u + 1, v)) add([u + 1, v], [u + 1, v + 1]);
    if (!has(u, v + 1)) add([u + 1, v + 1], [u, v + 1]);
    if (!has(u - 1, v)) add([u, v + 1], [u, v]);
  }
  let d = '';
  for (const start of [...next.keys()].sort()) {
    while (next.get(start)?.length) {
      const loop: [number, number][] = [start.split(',').map(Number) as [number, number]];
      for (;;) {
        const at = loop[loop.length - 1]!;
        const out = next.get(`${at[0]},${at[1]}`);
        const to = out?.shift();
        if (!to) break;
        if (to[0] === loop[0]![0] && to[1] === loop[0]![1]) break;
        loop.push(to);
      }
      // Corners only: a point between two sides of one direction goes.
      const corners = loop.filter((p, i) => {
        const a = loop[(i + loop.length - 1) % loop.length]!;
        const b = loop[(i + 1) % loop.length]!;
        return (p[0] - a[0]) * (b[1] - p[1]) !== (p[1] - a[1]) * (b[0] - p[0]);
      });
      d += `M${corners.map((p) => p.join(' ')).join('L')}Z`;
    }
  }
  return d;
}

let svg: string | null = null;

/**
 * The mark as SVG markup inside an `<svg viewBox=MARK_VIEWBOX>`: the
 * underlay, then each face's colours, each one traced path, then the
 * selection box.
 */
export function markSvg(): string {
  if (svg) return svg;
  const d = markDrawing();
  let s = d.underlay.map((u) => `<polygon points="${u.points}" fill="${u.fill}"/>`).join('');
  for (const f of d.faces) {
    const byColour = new Map<string, MarkRun[]>();
    for (const r of f.runs) byColour.set(r.fill, [...(byColour.get(r.fill) ?? []), r]);
    s += `<g transform="matrix(${f.matrix.join(' ')})">`;
    for (const [fill, runs] of byColour) s += `<path d="${tracePixels(runs)}" fill="${fill}"/>`;
    s += '</g>';
  }
  const sel = d.selection;
  s += `<polygon points="${sel.floor}" fill="${SELECTION.floor}" opacity="${SELECTION.floorOpacity}"/>`;
  s += `<g stroke="${SELECTION.edge}" stroke-width="${SELECTION.edgeWidth}" stroke-linecap="round" opacity="${SELECTION.edgeOpacity}">`;
  for (const [[x1, y1], [x2, y2]] of sel.edges) s += `<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}"/>`;
  s += '</g>';
  svg = s;
  return s;
}
