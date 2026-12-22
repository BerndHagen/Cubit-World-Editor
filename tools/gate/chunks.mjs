// Chunk deletion gate: the chunk at x -240 to -225, z 0 to 15 is given a
// floor of gold over its bedrock and a gold marker, saved, then deleted
// through `cubit stage` and saved again. On disk the chunk must be gone
// from its region and the marker in the chunk beside it, in the same
// region, still there; then the version's server, loading the area, must
// make the chunk anew: bedrock at the bottom again, the marker gone.
//
//   node tools/gate/chunks.mjs <version>... [--negative] [--out <folder>]
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

/** The block names in a one-block export. */
const exported = (file) => [...gunzipSync(readFileSync(file)).toString('latin1').matchAll(/minecraft:[a-z_]+/g)].map((m) => m[0]);

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'chunks', version, Number(process.env.CUBIT_GATE_PORT ?? 25613));
  const [major, minor] = version.split('.').map(Number);
  const bottom = major > 1 || minor >= 18 ? -64 : 0;
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r.ok;
  };
  const chunks = () => Number(/\((\d+) chunks\)/.exec(cubit(['info', world]).out)?.[1] ?? NaN);
  const blockAt = (x, y, z) => {
    const file = path.join(dir, `probe-${x}-${y}-${z}.schem`);
    return cubit(['stage', world, 'export', `${x}`, `${y}`, `${z}`, `${x}`, `${y}`, `${z}`, file], env).ok ? exported(file).find((n) => n !== 'minecraft:air') ?? 'minecraft:air' : 'unreadable';
  };

  if (!step(['fill', '-240', `${bottom}`, '0', '-225', `${bottom}`, '15', 'gold_block'])) return false;
  if (!step(['fill', '-235', '120', '5', '-235', '120', '5', 'gold_block'])) return false;
  if (!step(['fill', '-245', '120', '5', '-245', '120', '5', 'gold_block'])) return false;
  if (!step(['save'])) return false;
  const before = chunks();
  if (!step(['delete-chunks', '-240', '0', '-225', '15'])) return false;
  if (!step([negative ? 'discard' : 'save'])) return false;
  const after = chunks();
  const neighbour = blockAt(-245, 120, 5);
  const gone = negative ? after === before : after === before - 1;
  console.log(`  chunks on disk: ${before} -> ${after}${gone ? '' : ': FAIL'}; the marker beside it: ${neighbour}`);
  console.log(`  verify: ${verify(world)}`);

  const expected = [blockIs('BEDROCK-BACK', [-235, bottom, 5], 'bedrock'), blockIs('MARKER-GONE', [-235, 120, 5], 'gold_block', true)];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -227, 11]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative, extraOk: gone && neighbour === 'minecraft:gold_block' });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
