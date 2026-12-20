/**
 * Scripts: what their settings take, and the run the core is asked for.
 * The core reads a script's head and runs it (`cubit_world::script`); the
 * rules here tell the user before that what a setting lacks.
 */
import type { Dimension, RegionSpec, ScriptInfo, ScriptOperation, ScriptSetting } from '../shared/api';

/** A script to choose: one of the user's files, or one that comes with Cubit. */
export interface ScriptChoice {
  /** `own:` or `sample:` and the file's name. */
  id: string;
  file: string;
  source: string;
  info: ScriptInfo;
  own: boolean;
}

/** What the settings of a script are, by key; those left as the script has them are not in it. */
export type ScriptValues = Readonly<Record<string, string>>;

export const scriptTitle = (s: Pick<ScriptChoice, 'file' | 'info'>): string => s.info.name ?? s.file;

export const settingValue = (s: ScriptSetting, values: ScriptValues): string => values[s.key] ?? s.first;

/** Why a setting cannot be what it is, or null. */
export function settingProblem(s: ScriptSetting, value: string): string | null {
  const t = value.trim();
  if (s.kind === 'number' || s.kind === 'integer') {
    const n = Number(t);
    if (t === '' || !Number.isFinite(n)) return `${s.label}: a number is needed.`;
    if (s.kind === 'integer' && !Number.isInteger(n)) return `${s.label}: a whole number is needed.`;
    if (s.least !== null && n < s.least) return `${s.label}: at least ${s.least}.`;
    if (s.most !== null && n > s.most) return `${s.label}: at most ${s.most}.`;
  }
  if (s.kind === 'block' && !t) return `${s.label}: name a block.`;
  return null;
}

/** Why a script cannot run, or null. */
export function scriptProblem(script: ScriptChoice | null, values: ScriptValues): string | null {
  if (!script) return 'Choose a script.';
  const p = script.info.problem;
  if (p) return p.line ? `The script cannot run, line ${p.line}: ${p.message}` : `The script cannot run: ${p.message}`;
  for (const s of script.info.settings) {
    const problem = settingProblem(s, settingValue(s, values));
    if (problem) return problem;
  }
  return null;
}

export function scriptOperation(dimension: Dimension, region: RegionSpec, script: ScriptChoice, values: ScriptValues, seed: number): ScriptOperation {
  return {
    name: scriptTitle(script).slice(0, 200),
    dimension,
    region,
    source: script.source,
    settings: script.info.settings.map((s) => ({ key: s.key, value: settingValue(s, values) })),
    seed,
  };
}

/** The places after the point a number setting shows: as many as its own numbers have, at least two. */
export const settingDecimals = (s: ScriptSetting): number => {
  if (s.kind === 'integer') return 0;
  const places = [s.first, String(s.least ?? ''), String(s.most ?? '')].map((t) => t.split('.')[1]?.length ?? 0);
  return Math.min(6, Math.max(2, ...places));
};

/** A name not taken yet: `maze`, then `maze 2`. */
export function freeName(wanted: string, taken: readonly string[]): string {
  const has = (n: string) => taken.some((t) => t.toLowerCase() === n.toLowerCase());
  if (!has(wanted)) return wanted;
  for (let i = 2; ; i++) if (!has(`${wanted} ${i}`)) return `${wanted} ${i}`;
}

/** What a new script starts as. */
export const NEW_SCRIPT = `// @name My script
// @about What it does.
// @setting block block gold_block The block to place

// Puts the block on top of every column of the selection.
for (const { x, z } of selection.columns) {
  const y = world.highest(x, z);
  if (y !== null) world.set(x, y + 1, z, settings.block);
}
`;

/** Where line `line` (from 1) of a text starts and ends. */
export function lineSpan(text: string, line: number): [number, number] {
  const lines = text.split('\n');
  const at = Math.min(Math.max(line, 1), lines.length) - 1;
  const start = lines.slice(0, at).reduce((n, l) => n + l.length + 1, 0);
  return [start, start + lines[at]!.length];
}
