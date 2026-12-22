// Land of before 1.18 that 1.18 or later upgraded (Optimize World,
// --forceUpgrade) and nobody has gone to since: the game keeps it as a chunk
// still to make, its status "empty" with `below_zero_retrogen`, until it
// makes the part below y 0. It is finished land all the same.
//
// The older version's corpus world is upgraded by the newer server, which is
// ended before it loads a chunk. Cubit fills boxes in one such chunk at
// y 100, at y 5 and y 0, and one from y -20 to -17, sets a chest, and copies
// a box with its chest to another such chunk. The box below 0 must be left
// alone and said so. The server then loads both chunks: every block from y 0
// up must be there, the chest in the copy with its items, the land below
// made (deepslate) and nothing of the box below 0 in it.
//
// With --negative Cubit's edits are dropped: the server must find none.
//
//   node tools/gate/depths.mjs <from>:<to>... [--negative] [--keep] [--out <folder>]
//   node tools/gate/depths.mjs 1.16.5:1.18.2 1.17.1:1.21.4 1.16.5:26.3 1.13.2:26.3
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync, inflateSync } from 'node:zlib';

import { blockIs, cubit, parseArgs, prepare, report, runGates, runServer, upgradeOnly, verify } from './lib.mjs';
import { readNbt } from './mca.mjs';

const { versions: pairs, negative, out } = parseArgs();

/** Chunks of the world's overworld the game has still to make the depths of, as [x, z]. */
function awaiting(world) {
  const folder = [path.join(world, 'dimensions', 'minecraft', 'overworld', 'region'), path.join(world, 'region')].find((d) => existsSync(d));
  const found = [];
  for (const [rx, rz] of [[0, 0], [-1, 0], [0, -1], [-1, -1]]) {
    const file = path.join(folder, `r.${rx}.${rz}.mca`);
    if (!existsSync(file)) continue;
    const b = readFileSync(file);
    for (let i = 0; i < 1024; i++) {
      const entry = b.readUInt32BE(i * 4);
      if (!entry) continue;
      const at = (entry >>> 8) * 4096;
      const raw = b.subarray(at + 5, at + 4 + b.readUInt32BE(at));
      const c = readNbt(b[at + 4] === 1 ? gunzipSync(raw) : inflateSync(raw));
      if (/empty$/.test(c.Status) && /(spawn|heightmaps|full)$/.test(c.below_zero_retrogen?.target_status ?? '')) found.push([rx * 32 + (i & 31), rz * 32 + (i >> 5)]);
    }
  }
  return found;
}

await runGates(pairs, async (pair) => {
  const [from, to] = pair.split(':');
  const G = prepare(out, `depths-${from}`, to, Number(process.env.CUBIT_GATE_PORT ?? 25763));
  rmSync(G.world, { recursive: true, force: true });
  const source = prepare(out, 'depths-source', from, Number(process.env.CUBIT_GATE_PORT ?? 25764));
  mkdirSync(G.world, { recursive: true });
  cpSync(source.world, G.world, { recursive: true });
  rmSync(path.join(G.world, 'session.lock'), { force: true });
  await upgradeOnly(G.dir, to, 25763);
  const chunks = awaiting(G.world);
  if (chunks.length < 2) throw new Error('the upgrade left no chunk to make the depths of');
  const far = ([x, z]) => x * x + z * z;
  const [a, b] = chunks.sort((p, q) => far(q) - far(p));
  const [X, Z, X2, Z2] = [a[0] * 16, a[1] * 16, b[0] * 16, b[1] * 16];
  console.log(`  ${chunks.length} chunks await their depths; editing ${a} and ${b}`);

  const stage = (...args) => cubit(['stage', G.world, ...args.map(String)], G.env);
  const last = (r) => r.out.split(/\r?\n/).pop();
  const steps = [
    stage('fill', X + 2, 100, Z + 2, X + 5, 103, Z + 5, 'gold_block'),
    stage('fill', X + 2, 0, Z + 2, X + 5, 5, Z + 5, 'diamond_block'),
    stage('fill', X + 8, 100, Z + 8, X + 8, 100, Z + 8, 'chest'),
    stage('paste', X + 2, 100, Z + 2, X + 8, 103, Z + 8, X2 + 2, 120, Z2 + 2),
  ];
  const below = stage('fill', X + 2, -20, Z + 2, X + 5, -17, Z + 5, 'emerald_block');
  console.log(`  below 0: ${last(below)}`);
  const told = / 0 blocks /.test(last(below)) && /nothing below y 0 in 1 chunks/.test(last(below));
  const made = steps.every((s) => s.ok);
  if (!made) console.log(`  ${steps.filter((s) => !s.ok).map(last).join(' | ')}`);
  if (negative) stage('discard');
  else console.log(`  ${last(stage('save'))}`);

  const expected = [
    blockIs('GOLD', [X + 3, 101, Z + 3], 'gold_block'),
    blockIs('DIAMOND-0', [X + 3, 0, Z + 3], 'diamond_block'),
    blockIs('DIAMOND-5', [X + 3, 5, Z + 3], 'diamond_block'),
    blockIs('CHEST', [X + 8, 100, Z + 8], 'chest'),
    blockIs('COPY-GOLD', [X2 + 3, 121, Z2 + 3], 'gold_block'),
    blockIs('COPY-CHEST', [X2 + 8, 120, Z2 + 8], 'chest'),
    // What the game makes itself, its deepest layer.
    ...(negative ? [] : [blockIs('GAME-DEPTHS', [X + 3, -64, Z + 3], 'bedrock')]),
    blockIs('GAME-NO-EMERALD', [X + 3, -18, Z + 3], 'emerald_block', true),
  ];
  const log = await runServer(G.dir, G.java, [`forceload add ${X} ${Z} ${X + 15} ${Z + 15}`, `forceload add ${X2} ${Z2} ${X2 + 15} ${Z2 + 15}`, 'say WAITING', 'say WAITING', 20000, ...expected.map(([, command]) => command)]);
  const checked = verify(G.world);
  console.log(`  verify: ${checked}`);
  // The game's own trouble with old land around the two chunks: the pieces of a village it
  // began in an older version, a spawner of a structure it makes anew.
  const own = /Failed to read field \(pool_element|Failed to fetch mob spawner entity|Error loading chunk .*structure/;
  return report({ expected, log: log.split(/\r?\n/).filter((l) => !own.test(l)).join('\n'), negative, extraOk: made && told && /byte for byte/.test(checked) });
});
