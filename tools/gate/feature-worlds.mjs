// Features in real worlds: every kind the version has, scattered over land
// of the corpus's world by `cubit stage features`, over a lake of water, in
// the rock and under a roof made for them, and saved. The version's server
// loads the box, ticks it for 20 s and saves it: it must complain of
// nothing, and every block the features set must still be there (`cubit
// stage count` before and after), but for what falls, flows or grows.
//
//   node tools/gate/feature-worlds.mjs <version>... [--out <folder>]
import path from 'node:path';

import { cubit, forceload, parseArgs, prepare, problemsIn, runGates, runServer, verify } from './lib.mjs';

const { versions, out } = parseArgs();
await runGates(versions, async (version) => {
  const { world, dir, java, env } = prepare(out, 'feature-worlds', version, Number(process.env.CUBIT_GATE_PORT ?? 25655));
  const stage = (...a) => cubit(['stage', world, ...a.map(String)], env);
  // Chunks -16 to -13, -2 to 1, near the corpus worlds' spawns, from y 100 up.
  const [X1, Z1, X2, Z2] = [-256, -32, -193, 31];
  const kinds = cubit(['feature-kinds']).out.split(/\r?\n/).filter(Boolean).map((l) => l.split('\t')[0]);
  const steps = [
    ['fill', X1, 100, Z1, X2, 200, Z2, 'air'],
    ['fill', X1, 100, Z1, X2, 130, Z2, 'stone'],
    ['fill', X1, 131, Z1, X2, 133, Z2, 'dirt'],
    ['fill', X1, 134, Z1, X2, 134, Z2, 'grass_block'],
    // A pond of sand and water in one quarter, sand in another, a roof over a third.
    ['fill', X1 + 2, 124, Z1 + 2, X1 + 29, 124, Z1 + 29, 'sand'],
    ['fill', X1 + 2, 125, Z1 + 2, X1 + 29, 134, Z1 + 29, 'water'],
    ['fill', X1 + 34, 133, Z1 + 2, X1 + 61, 134, Z1 + 29, 'sand'],
    ['fill', X1 + 2, 170, Z1 + 34, X1 + 29, 172, Z1 + 61, 'netherrack'],
  ];
  let ok = steps.every((s) => stage(...s).ok);
  const made = stage('features', X1 + 4, 104, Z1 + 4, X2 - 4, 172, Z2 - 4, kinds.join(','), 3, 11);
  const name = /Left out[^:]*: (.*)/.exec(made.out)?.[1] ?? '';
  console.log(`  ${made.out.split(/\r?\n/).filter(Boolean).pop()}${name ? `; left out ${name}` : ''}`);
  ok &&= made.ok && Number(/(\d+) blocks/.exec(made.out)?.[1]) > 500 && stage('save').ok;
  const counted = () => new Map(stage('count', X1, 100, Z1, X2, 200, Z2).out.split(/\r?\n/).map((l) => l.split('\t')).filter((p) => p.length > 1).map(([n, b]) => { const block = b.replace(/\[.*/, ''); return [block, Number(n.replace(/\D/g, ''))]; }).reduce((m, [b, n]) => m.set(b, (m.get(b) ?? 0) + n), new Map()));
  const before = counted();
  const log = await runServer(dir, java, [...forceload(version, [X1, Z1, X2, Z2]), 'say LOADED', 20000]);
  const problems = problemsIn(log);
  const after = counted();
  // Plants of the game's own take turns with air and each other, mushrooms on a log go in daylight; water and lava run.
  const moves = /air$|_mushroom$|water|lava|grass$|grass_block|dirt|podzol|kelp|sugar_cane|bamboo|cactus|vine|obsidian|cobblestone$|stone$|bubble|amethyst_bud|amethyst_cluster|sand|gravel|magma|ice$/;
  const lost = [...before].filter(([b, n]) => !moves.test(b) && (after.get(b) ?? 0) !== n).map(([b, n]) => `${b} ${n} then ${after.get(b) ?? 0}`);
  const plants = [...before].filter(([b, n]) => /kelp|sugar_cane|bamboo|cactus$|coral/.test(b) && (after.get(b) ?? 0) < n * 0.9).map(([b, n]) => `${b} ${n} then ${after.get(b) ?? 0}`);
  console.log(`  ${before.size} kinds of block; ${lost.length ? `changed: ${lost.slice(0, 8).join(', ')}` : 'what stands still is all there'}${plants.length ? `; plants lost: ${plants.join(', ')}` : ''}; server: ${problems.length} warnings or errors`);
  for (const p of problems.slice(0, 3)) console.log(`    ${p.trim().slice(0, 220)}`);
  ok &&= lost.length === 0 && plants.length === 0 && problems.length === 0 && /byte for byte/.test(verify(world));
  console.log(`  gate: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
