// Fire gate: which blocks fire clings to in the view, compared with the game.
//
// The server sets 400 fires in the air with time standing still, each between
// blocks chosen at random that burn, hold or do neither, and shapes each as it
// does a fire a player lights. `joins_check` then works every one out from the blocks around it
// (`cubit_registry::joins`), as Cubit does for worlds that do not store it.
//
//   cargo build --release -p cubit-world --example joins_check
//   node tools/gate/fire.mjs <version>... [--out <folder>]
import { execFileSync } from 'node:child_process';
import path from 'node:path';

import { forceload, parseArgs, prepare, repo, runGates, runServer } from './lib.mjs';

const { versions, out } = parseArgs();
const AROUND = ['air', 'air', 'stone', 'glass', 'oak_planks', 'oak_leaves[persistent=true]', 'white_wool', 'oak_log', 'oak_slab', 'oak_slab[type=top]', 'oak_slab[waterlogged=true]', 'oak_fence', 'oak_stairs[facing=east]', 'crimson_planks', 'bookshelf', 'stone_slab', 'tnt', 'hay_block'];
const STEPS = [[0, -1, 0], [0, 1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
/** The same blocks each run. */
let seed = 7;
const random = (n) => (seed = (seed * 48271) % 2147483647) % n;

await runGates(versions, async (version) => {
  const { dir, world, java } = prepare(out, 'fire', version, Number(process.env.CUBIT_GATE_PORT ?? 25691));
  const commands = [...forceload(version, [-128, -128, -33, -33]), 'say LOADED', '', '', 'tick freeze'];
  for (let i = 0; i < 400; i += 1) {
    const [x, y, z] = [-126 + (i % 20) * 4, 200, -126 + Math.floor(i / 20) * 4];
    for (const [dx, dy, dz] of STEPS) {
      const block = AROUND[random(AROUND.length)];
      if (block !== 'air') commands.push(`setblock ${x + dx} ${y + dy} ${z + dz} minecraft:${block}`);
    }
    commands.push(`setblock ${x} ${y} ${z} minecraft:fire`);
  }
  await runServer(dir, java, [...commands, 'save-all flush', '', '']);
  const check = path.join(repo, 'target', 'release', 'examples', `joins_check${process.platform === 'win32' ? '.exe' : ''}`);
  const said = execFileSync(check, [world, world, '-8', '-8', '-3', '-3', 'only=fire']).toString().trim();
  console.log(said.replace(/^/gm, '  '));
  const [, compared, clinging] = /(\d+) blocks that join compared, (\d+) of them not stored/.exec(said) ?? [];
  return Number(compared) === 400 && Number(clinging) > 40 && / 0 differences$/.test(said);
});
