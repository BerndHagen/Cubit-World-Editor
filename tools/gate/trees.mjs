// Tree gate, in two parts.
//
// Shapes (26.3): the server grows 192 trees of each of 25 kinds on level
// ground (tree-samples.mjs) and Cubit grows 1,500 (`cubit tree-samples`).
// For every block at every place around the foot, how often it is there
// must agree, as must how many of each block a tree has and how many trees
// find no room: each within what chance allows between that many trees
// (4.5 standard errors for a place, of which a few in a thousand rare ones
// may pass it; 4 for the counts). Not compared: bee nests and the moss a
// pale oak lays on the ground, which Cubit leaves out, and shelf
// mushrooms, which Cubit places by its own rule.
//
// Forests (each version named): one of the version's kinds over a meadow,
// saved. The server counts the logs and leaves (`clone ... filtered`),
// lets leaves decay for 12 s at 3,000 times the usual pace, and counts again: every one is
// still there. A loose leaf set by the server is gone by then, so the time
// was enough for one to decay.
//
// With --negative the shapes of each kind are compared with the kind after
// it, and the forests are discarded instead of saved.
//
//   node tools/gate/trees.mjs <version>... [--negative] [--shapes] [--out <folder>]
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';

import { before } from './convert-source.mjs';
import { cubit, forceload, parseArgs, problemsIn, runGates, saidIn, verify } from './lib.mjs';
import { prepareOpen, session, sleep } from './player-session.mjs';
import { growSamples, KINDS } from './tree-samples.mjs';

const argv = process.argv.slice(2);
const shapes = argv.includes('--shapes');
const { versions, negative, out } = parseArgs(argv.filter((a) => a !== '--shapes'));

const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25642);
const IGNORED = new Set(['bee_nest', 'pale_moss_block', 'short_grass', 'tall_grass', 'pale_moss_carpet', 'moss_block', 'azalea', 'flowering_azalea', 'shelf_mushroom']);
const CUBITS = { poplar: 'yellow_poplar' };
const name = (state) => state.split('[')[0];

/** How often each block is at each place, and how many of it each tree has. */
function tally(trees, ignored) {
  const places = new Map();
  const counts = new Map();
  for (const tree of trees) {
    const own = new Map();
    for (const [x, y, z, state] of tree) {
      const block = name(state);
      if (ignored.has(block)) continue;
      const key = `${block} ${x} ${y} ${z}`;
      places.set(key, (places.get(key) ?? 0) + 1);
      own.set(block, (own.get(block) ?? 0) + 1);
    }
    for (const [block, n] of own) counts.set(block, [...(counts.get(block) ?? []), n]);
  }
  return { places, counts, n: trees.length };
}

function compareShapes(kind, game, cubits) {
  // Mangroves carry moss carpets of their own.
  const g = tally(game.trees, IGNORED);
  const grown = cubits.filter(Boolean);
  const c = tally(grown, IGNORED);
  let off = 0;
  const all = new Set([...g.places.keys(), ...c.places.keys()]);
  for (const key of all) {
    const [a, b] = [g.places.get(key) ?? 0, c.places.get(key) ?? 0];
    const p = (a + b) / (g.n + c.n);
    const error = Math.sqrt(Math.max(p * (1 - p), 1 / c.n) * (1 / g.n + 1 / c.n));
    if (Math.abs(a / g.n - b / c.n) / error > 4.5) off++;
  }
  const notes = [];
  for (const block of new Set([...g.counts.keys(), ...c.counts.keys()])) {
    const stat = (t) => {
      const values = t.counts.get(block) ?? [];
      const mean = values.reduce((s, v) => s + v, 0) / t.n;
      return [mean, (values.reduce((s, v) => s + v * v, 0) / t.n - mean * mean) / t.n];
    };
    const [[ma, va], [mb, vb]] = [stat(g), stat(c)];
    // A block every tree has as many of has no spread: then the counts are the same.
    if (Math.abs(ma - mb) > 4 * Math.sqrt(va + vb) + 1e-9) notes.push(`${block} ${ma.toFixed(2)} and ${mb.toFixed(2)} a tree`);
  }
  const fail = [game.failed / (game.failed + g.n), 1 - grown.length / cubits.length];
  if (Math.abs(fail[0] - fail[1]) > 4 * Math.sqrt((0.25 / (game.failed + g.n)))) notes.push(`no room ${fail.map((f) => f.toFixed(2)).join(' and ')}`);
  const ok = off <= Math.max(1, all.size * 0.002) && notes.length === 0;
  console.log(`  ${ok ? 'same' : 'DIFFERS'}  ${kind}: ${all.size} places, ${off} apart${notes.length ? `; ${notes.join('; ')}` : ''}`);
  return ok;
}

let shapesOk = true;
if (shapes) {
  console.log('== the shapes of 26.3');
  const read = (kind) => path.join(out, `trees-${kind}.json`);
  // Samples of an earlier run in the same folder are used again.
  const missing = KINDS.filter(([k]) => !existsSync(read(k)));
  const failed = missing.length > 0 ? await growSamples(out, missing) : new Map();
  for (const [i, [kind]] of KINDS.entries()) {
    const trees = JSON.parse(readFileSync(read(kind), 'utf8'));
    const game = { trees, failed: failed.get(kind)?.failed ?? 192 - trees.length };
    const other = negative ? KINDS[(i + 1) % KINDS.length][0] : kind;
    const r = cubit(['tree-samples', CUBITS[other] ?? other, '1500']);
    if (!r.ok) throw new Error(r.out.slice(0, 300));
    const same = compareShapes(kind, game, r.out.split(/\r?\n/).map((l) => JSON.parse(l)));
    if (same === negative) shapesOk = false;
  }
  console.log(`  ${negative ? 'negative control' : 'shapes'}: ${shapesOk ? 'PASS' : 'FAIL'}`);
}

/** A kind with what its trunk and crown are, and the first version with them. Azaleas and mangroves have loose leaves in the game too. */
const FORESTS = [
  ['oak', 'oak', 'oak', '1.13'],
  ['large_oak', 'oak', 'oak', '1.13'],
  ['tall_birch', 'birch', 'birch', '1.13'],
  ['spruce', 'spruce', 'spruce', '1.13'],
  ['large_spruce', 'spruce', 'spruce', '1.13'],
  ['large_jungle', 'jungle', 'jungle', '1.13'],
  ['acacia', 'acacia', 'acacia', '1.13'],
  ['dark_oak', 'dark_oak', 'dark_oak', '1.13'],
  ['cherry', 'cherry', 'cherry', '1.20'],
  ['pale_oak', 'pale_oak', 'pale_oak', '1.21.4'],
  ['red_poplar', 'poplar', 'red_poplar', '26.3'],
];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepareOpen(out, 'trees', version, PORT);
  const kinds = FORESTS.filter(([, , , since]) => !before(version, since));
  const trunks = [...new Set(kinds.map(([, t]) => `${t}_log`))];
  const crowns = [...new Set(kinds.map(([, , c]) => `${c}_leaves`))];
  // The meadow, 24 x 24, and the air trees reach into, 8 blocks more to every side.
  const steps = [
    ['fill', '-260', '99', '-20', '-221', '141', '19', 'air'],
    ['fill', '-252', '99', '-12', '-229', '99', '11', 'dirt'],
    ['fill', '-252', '100', '-12', '-229', '100', '11', 'grass_block'],
    ['forest', '-252', '100', '-12', '-229', '101', '11', kinds.map(([k]) => k).join(','), '12'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  // The player joins here: the server counts them near only where they joined, until they walk.
  const spawn = cubit(['data', world, 'set', 'spawn_x', '-240', 'set', 'spawn_y', '101', 'set', 'spawn_z', '0'], env);
  if (!spawn.ok) throw new Error(spawn.out);
  console.log(`  verify: ${verify(world)}`);
  const blocks = [...trunks, ...crowns];
  // Two layers of 20, as the server clones at most 32,768 blocks at once.
  const count = blocks.flatMap((b) => [101, 121].map((y) => `clone -260 ${y} -20 -221 ${y + 19} 19 -260 170 -20 filtered minecraft:${b} force`));
  const spread = (speed) => `gamerule ${before(version, '1.21.11') ? 'randomTickSpeed' : 'random_tick_speed'} ${speed}`;
  const loose = [-240, 150, 0];
  // A player stands by: before 1.21.9 only chunks near one have their leaves decay.
  const log = await session({ dir, java, version, port: PORT }, async (say) => {
    for (const c of [...forceload(version, [-272, -32, -209, 31]), spread(0), 'gamemode creative Cubit', `setblock ${loose.join(' ')} minecraft:oak_leaves[distance=7,persistent=false]`]) say(c);
    await sleep(6000);
    count.forEach(say);
    say('fill -260 170 -20 -221 189 19 minecraft:air');
    say(spread(3000));
    await sleep(12000);
    say(spread(0));
    say(`execute unless block ${loose.join(' ')} minecraft:oak_leaves run say LOOSE-LEAF-DECAYS`);
    count.forEach(say);
    await sleep(1000);
  });
  const cloned = [...log.matchAll(/Successfully cloned (\d+) block|No blocks were cloned|(\d+) blocks? cloned/g)].map((m) => Number(m[1] ?? m[2] ?? 0));
  const half = blocks.length * 2;
  const of = (list) => blocks.map((_, i) => list[2 * i] + list[2 * i + 1]);
  const [planted, kept] = [of(cloned.slice(0, half)), of(cloned.slice(half))];
  const problems = problemsIn(log).filter((l) => !/lost connection|moved too quickly|moved wrongly/.test(l));
  for (const l of problems.slice(0, 5)) console.log(`    ${l.trim().slice(0, 220)}`);
  console.log(`  ${blocks.map((b, i) => `${b} ${planted[i]}${planted[i] === kept[i] ? '' : ` then ${kept[i]}`}`).join(', ')}`);
  const decays = saidIn(log).has('LOOSE-LEAF-DECAYS');
  if (!decays) console.log('  the loose leaf is still there: the time tells nothing');
  const answered = cloned.length === 2 * half && decays && problems.length === 0;
  const forest = negative ? cloned.every((n) => n === 0) : planted.every((n, i) => n === kept[i]) && planted.filter((n) => n > 0).length >= blocks.length * 0.7;
  console.log(`  verify after the game saved: ${verify(world)}`);
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${answered && forest ? 'PASS' : 'FAIL'}`);
  return answered && forest;
});
if (!shapesOk) process.exitCode = 1;
