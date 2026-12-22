/**
 * Formulas over a selection (WorldEdit's //generate, //generatebiome and
 * //deform) and copies of it around an axis (//revolve): their settings,
 * examples, and the operations the core runs.
 */
import type { Dimension, EditOperation, FormulaOrigin, RegionSpec, TerrainOperation } from '../shared/api';
import { patternEntries, type Box, type PatternRow, type Vec3 } from './edit.ts';
import { boxLines } from './objects.ts';

export interface FormulaSettings {
  /** Blocks set where the expression is above 0, or each taken from where it leaves x, y and z. */
  action: 'generate' | 'deform';
  text: string;
  origin: FormulaOrigin;
  hollow: boolean;
  /** Deform: the blocks come from the copy, not from the world. */
  fromCopy?: boolean;
}

export interface FormulaExample {
  name: string;
  action: FormulaSettings['action'];
  text: string;
  origin: FormulaOrigin;
}

export const FORMULA_EXAMPLES: readonly FormulaExample[] = [
  { name: 'Ellipsoid', action: 'generate', text: 'x^2 + y^2 + z^2 < 1', origin: 'scaled' },
  { name: 'Ring', action: 'generate', text: '(0.75 - sqrt(x^2 + z^2))^2 + y^2 < 0.25^2', origin: 'scaled' },
  { name: 'Hills', action: 'generate', text: 'y < 0.5 * sin(x * 4) * cos(z * 4)', origin: 'scaled' },
  { name: 'Spiral ramp', action: 'generate', text: 'r = sqrt(x^2 + z^2);\nturn = (atan2(z, x) / pi + 1) / 2;\nup = (y + 1) * 1.5 - turn;\nr < 1 && r > 0.4 && up - floor(up) < 0.15', origin: 'scaled' },
  { name: 'Rolling land', action: 'generate', text: 'y < 2 * perlin(1, x, 0, z, 2, 4, 0.5) - 1', origin: 'scaled' },
  { name: 'Ridges', action: 'generate', text: 'y < 2 * ridgedmulti(1, x, 0, z, 1, 4) - 1', origin: 'scaled' },
  { name: 'Caves', action: 'generate', text: 'abs(perlin(1, x, y, z, 0.06, 3, 0.5) - 0.5) < 0.04', origin: 'world' },
  { name: 'Cells of wool', action: 'generate', text: 'type = 35;\ndata = floor(voronoi(1, x, y, z, 0.15) * 15.99);\n1', origin: 'world' },
  { name: 'Snow on what stands', action: 'generate', text: 'type = 78;\ndata = 0;\nqueryRel(0, 0, 0, 0, 0) && !queryRel(0, -1, 0, 0, 0)', origin: 'world' },
  { name: 'Rough', action: 'deform', text: 'y += 6 * perlin(1, x, 0, z, 0.1, 3, 0.5) - 3', origin: 'world' },
  { name: 'Wave', action: 'deform', text: 'y -= 0.2 * sin(x * 5)', origin: 'scaled' },
  { name: 'Twist', action: 'deform', text: 'rotate(x, z, y * pi / 32)', origin: 'center' },
  { name: 'Turn by 45 degrees', action: 'deform', text: 'rotate(x, z, pi / 4)', origin: 'center' },
  { name: 'Lean', action: 'deform', text: 'x -= 0.5 * y', origin: 'center' },
  { name: 'Upside down', action: 'deform', text: 'y = -y', origin: 'scaled' },
  { name: 'Twice as large', action: 'deform', text: 'x /= 2; y /= 2; z /= 2', origin: 'scaled' },
];

export const DEFAULT_FORMULA: FormulaSettings = { action: 'generate', text: '', origin: 'scaled', hollow: false };
export const FORMULA_MAX = 2000;

export const ORIGIN_WORDS: Record<FormulaOrigin, string> = {
  scaled: 'x, y and z run from -1 to 1 across the selection.',
  center: 'x, y and z count blocks from the middle of the selection.',
  world: "x, y and z are the world's own coordinates.",
};

/** An expression on one line and short, for a name in the history. */
const brief = (text: string) => {
  const line = text.trim().replace(/\s+/g, ' ');
  return line.length > 80 ? `${line.slice(0, 77)}...` : line;
};

/** What a formula takes of a region. */
export function formulaRegion(region: RegionSpec, text: string, origin: FormulaOrigin, hollow: boolean): RegionSpec {
  return { kind: 'formula', parts: [region], expression: text.trim(), origin, hollow };
}

export function generateOperation(dimension: Dimension, bounds: Box, region: RegionSpec, f: FormulaSettings, rows: readonly PatternRow[]): EditOperation {
  const pattern = patternEntries(rows);
  const what = pattern.map((p) => p.block.replace(/^minecraft:/, '')).join(', ');
  return {
    name: `Generate ${what}${f.hollow ? ', hollow,' : ''} where ${brief(f.text)}`.slice(0, 200),
    dimension,
    from: bounds.min,
    to: bounds.max,
    pattern,
    mask: null,
    region: formulaRegion(region, f.text, f.origin, f.hollow),
  };
}

export function deformOperation(dimension: Dimension, region: RegionSpec, f: FormulaSettings): TerrainOperation {
  return { name: `Deform ${f.fromCopy ? 'the copy ' : ''}by ${brief(f.text)}`, dimension, region, kind: 'deform', thickness: 1, pattern: [], expression: f.text.trim(), origin: f.origin, ...(f.fromCopy ? { fromClipboard: true } : {}) };
}

// ----- Revolve ---------------------------------------------------------------

export const REVOLVE_MAX = 360;

export function revolveOperation(dimension: Dimension, region: RegionSpec, count: number, axis: readonly [number, number]): TerrainOperation {
  return { name: `Revolve to ${count} around ${axis[0]} ${axis[1]}`, dimension, region, kind: 'revolve', thickness: 1, pattern: [], count, axis: [axis[0], axis[1]] };
}

/**
 * Where the copies go: the selection's box turned around the axis for each
 * copy but the first, which is the selection, and the axis from its lowest
 * height to its highest. Past `most` copies, evenly chosen ones.
 */
export function revolveLines(box: Box, count: number, axis: readonly [number, number], pad: number, most = 64): Vec3[] {
  const corners = boxLines({ min: box.min.map((v) => v - pad) as Vec3, max: box.max.map((v) => v + 1 + pad) as Vec3 });
  // The middle of the axis's block.
  const [cx, cz] = [axis[0] + 0.5, axis[1] + 0.5];
  const out: Vec3[] = [[cx, box.min[1], cz], [cx, box.max[1] + 1, cz]];
  const shown = Math.min(count - 1, most);
  for (let k = 1; k <= shown; k++) {
    const i = count - 1 <= most ? k : Math.round((k * (count - 1)) / most);
    const angle = (2 * Math.PI * i) / count;
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    for (const [x, y, z] of corners) out.push([cx + (x - cx) * c - (z - cz) * s, y, cz + (x - cx) * s + (z - cz) * c]);
  }
  return out;
}
