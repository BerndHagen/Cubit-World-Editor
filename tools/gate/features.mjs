// Feature gate: Cubit's natural features (crates/cubit-world/src/feature.rs)
// against those the game's server places (feature-samples.mjs), 192 of each of
// 30 kinds in the surroundings each is for, and 1,500 of Cubit's in the same
// (`cubit feature-samples`).
//
// For every block at every place around the middle, how often it is there
// must agree, as must how many of each block a feature has, on average and
// in their spread, and how many find no place: each within what chance
// allows (4.5 standard errors for a place, of which a few in a thousand may
// pass it; 4 for the averages, 5 for the spread). Block states are compared
// by name; which way what lies turned (logs, hay) as well. An ice crevasse
// has the amounts and the spread of the game's; of its places 8 in 100 may
// differ, as how the game winds it was worked out from the ones it placed.
//
//   node tools/gate/features.mjs [kind]... [--negative] [--samples <folder>]
//
// With --negative each kind is compared with the next that is another feature. Samples in
// the folder are used again; without it they are made anew.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { featureSamples, FEATURES, versionOf } from './feature-samples.mjs';
import { cubit } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const at = argv.indexOf('--samples');
const own = at < 0;
const out = own ? mkdtempSync(path.join(os.tmpdir(), 'cubit-features-')) : path.resolve(argv[at + 1]);
mkdirSync(out, { recursive: true });
const named = argv.filter((a, i) => !a.startsWith('--') && (own || i !== at + 1));
const kinds = FEATURES.filter(([k]) => named.length === 0 || named.includes(k));

/**
 * The block and what of its state is compared: which way it lies, where not
 * upright (26.3 leaves a state's usual values out). A coral's colour is one
 * of five by chance; together they show its shape five times as clearly.
 */
const name = (s) =>
  s
    .replace(/\[(.*)\]/, (_, p) => { const axis = /axis=[xz]/.exec(p); return axis ? `[${axis[0]}]` : ''; })
    .replace(/^(tube|brain|bubble|fire|horn)_coral/, 'coral');
/** The game's lie 32 blocks apart: what reaches 16 or more is found on the other side. */
const wrapped = (v) => ((((v + 16) % 32) + 32) % 32) - 16;
const tally = (features) => {
  const places = new Map();
  const counts = new Map();
  for (const f of features) {
    const mine = new Map();
    for (const [x, y, z, s] of f) {
      const b = name(s);
      const key = `${wrapped(x)} ${y} ${wrapped(z)} ${b}`;
      places.set(key, (places.get(key) ?? 0) + 1);
      mine.set(b, (mine.get(b) ?? 0) + 1);
    }
    for (const [b, n] of mine) counts.set(b, [...(counts.get(b) ?? []), n]);
  }
  return { n: features.length, places, counts };
};
const stat = (t, b) => {
  const v = t.counts.get(b) ?? [];
  const mean = v.reduce((s, x) => s + x, 0) / t.n;
  const m2 = v.reduce((s, x) => s + (x - mean) ** 2, (t.n - v.length) * mean ** 2) / t.n;
  const m4 = v.reduce((s, x) => s + (x - mean) ** 4, (t.n - v.length) * mean ** 4) / t.n;
  return { mean, variance: m2, meanError: m2 / t.n, spreadError: Math.max(0, m4 - m2 * m2) / t.n };
};

const sampleOf = (kind) => path.join(out, `feature-${kind[0]}.json`);
// Five kinds are what one run of the server has time for.
const missing = kinds.filter((k) => !existsSync(sampleOf(k)));
for (const version of new Set(missing.map(versionOf))) {
  const its = missing.filter((k) => versionOf(k) === version);
  for (let i = 0; i < its.length; i += 5) await featureSamples(out, its.slice(i, i + 5));
}

let ok = true;
for (const [i, kind] of kinds.entries()) {
  const made = JSON.parse(readFileSync(sampleOf(kind), 'utf8'));
  // Sampled in areas of 64.
  const failed = (64 - (made.length % 64)) % 64;
  const featureOf = (k) => k[5]?.kind ?? k[0];
  const next = negative ? [...kinds.slice(i + 1), ...kinds].find((k) => featureOf(k) !== featureOf(kind)) : kind;
  const mine = featureOf(next);
  const r = cubit(['feature-samples', mine, '1500', kind[2], kind[3], ...(kind[4] ? [String(kind[4])] : []), ...(kind[5]?.ceiling ? [kind[5].ceiling] : [])]);
  if (!r.ok) throw new Error(r.out.slice(0, 300));
  const all = r.out.split(/\r?\n/).filter(Boolean).map((l) => JSON.parse(l));
  const [g, c] = [tally(made), tally(all.filter(Boolean))];
  const keys = new Set([...g.places.keys(), ...c.places.keys()]);
  const apart = [];
  for (const key of keys) {
    const [a, b] = [(g.places.get(key) ?? 0) / g.n, (c.places.get(key) ?? 0) / c.n];
    const p = (a * g.n + b * c.n) / (g.n + c.n);
    const z = Math.abs(a - b) / Math.sqrt(Math.max(p * (1 - p), 1 / c.n) * (1 / g.n + 1 / c.n));
    if (z > 4.5) apart.push([z, `${key}: ${a.toFixed(2)} and ${b.toFixed(2)}`]);
  }
  const notes = [];
  for (const b of new Set([...g.counts.keys(), ...c.counts.keys()])) {
    const [x, y] = [stat(g, b), stat(c, b)];
    if (Math.abs(x.mean - y.mean) > 4 * Math.sqrt(x.meanError + y.meanError) + 1e-9) notes.push(`${b} ${x.mean.toFixed(1)} and ${y.mean.toFixed(1)} each`);
    else if (Math.abs(x.variance - y.variance) > 5 * Math.sqrt(x.spreadError + y.spreadError) + 1e-9) notes.push(`${b} spread ${Math.sqrt(x.variance).toFixed(1)} and ${Math.sqrt(y.variance).toFixed(1)}`);
  }
  const none = [failed / (failed + made.length), 1 - c.n / all.length];
  if (Math.abs(none[0] - none[1]) > 4 * Math.sqrt(0.25 / (failed + made.length))) notes.push(`no place ${none.map((f) => f.toFixed(2)).join(' and ')}`);
  const same = made.length > 0 && apart.length <= Math.max(1, keys.size * (kind[5]?.near ?? 0.002)) && notes.length === 0;
  if (same === negative) ok = false;
  console.log(`${same ? 'same   ' : 'DIFFERS'}  ${kind[0]}: ${keys.size} places, ${apart.length} apart${notes.length ? `; ${notes.join('; ')}` : ''}`);
  if (!same && !negative) for (const [, l] of apart.sort((a, b) => b[0] - a[0]).slice(0, Number(process.env.SHOW ?? 3))) console.log(`           ${l} (the game's and Cubit's)`);
}
if (own) rmSync(out, { recursive: true, force: true });
console.log(`${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
process.exit(ok ? 0 : 1);
