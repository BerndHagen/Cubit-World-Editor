// Tools gate: a brush stroke, a lasso across the border of regions -1/-1
// and -1/0 (z 0), a magic wand fill, a stack of a chest and stairs across
// that border, and smoothing a spike with a chest buried in it, staged
// through the app's native module (tools-edit.mjs), saved and checked by
// each version's server. For the smoothing the server reports the spike's
// column block by block: it must be lower, solid to its top, and keep its
// one chest (with its data, 1.14 on).
//
//   node tools/gate/tools.mjs <version>... [--negative] [--out <folder>]
//
// Needs the native module built (npm run native in app/).
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { blockIs, forceload, nativeModule, parseArgs, prepare, report, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const editScript = path.join(path.dirname(fileURLToPath(import.meta.url)), 'tools-edit.mjs');
const BLOCKS = ['stone', 'chest', 'air'];
const LOW = 99;
const HIGH = 112;

await runGates(versions, async (version) => {
  const { dir, world, java, env, old113 } = prepare(out, 'tools', version, Number(process.env.CUBIT_GATE_PORT ?? 25610));
  const edit = spawnSync(process.execPath, [editScript, nativeModule, world, ...(negative ? ['--negative'] : [])], { encoding: 'utf8', env: { ...process.env, ...env } });
  console.log(`${edit.stdout}${edit.stderr}`.trimEnd());
  if (edit.status !== 0) return false;
  console.log(`  verify: ${verify(world)}`);
  const expected = [
    // Brush: the centre and its six neighbours, not the corner block beside them.
    ...[[-245, 105, -8], [-244, 105, -8], [-246, 105, -8], [-245, 104, -8], [-245, 106, -8], [-245, 105, -7], [-245, 105, -9]].map((p, i) => blockIs(`BRUSH-${i}`, p, 'glass')),
    blockIs('BRUSH-CORNER-CLEAR', [-244, 106, -8], 'glass', true),
    // Lasso: its corners and inside, on both sides of z 0; not beyond its long side.
    ...[[-250, 101, -2], [-246, 101, -2], [-250, 101, 2], [-248, 101, 0]].map((p, i) => blockIs(`LASSO-${i}`, p, 'oak_planks')),
    blockIs('LASSO-OUTSIDE-CLEAR', [-247, 101, 2], 'oak_planks', true),
    // Wand: every floor block changed.
    ...[[-250, 100, -12], [-240, 100, -4], [-245, 100, -8]].map((p, i) => blockIs(`WAND-${i}`, p, 'polished_andesite')),
    blockIs('WAND-NO-BRICKS', [-241, 100, -5], 'stone_bricks', true),
    // Stack: two copies south of the original, across z 0.
    blockIs('STACK-SOURCE', [-240, 101, -2], 'chest[facing=east]'),
    blockIs('STACK-CHEST-1', [-240, 101, 0], 'chest[facing=east]'),
    blockIs('STACK-CHEST-2', [-240, 101, 2], 'chest[facing=east]'),
    blockIs('STACK-STAIRS-1', [-239, 101, 0], 'oak_stairs[facing=north]'),
    blockIs('STACK-STAIRS-2', [-239, 101, 2], 'oak_stairs[facing=north]'),
    blockIs('STACK-BASE-2', [-239, 100, 3], 'stone'),
    ...(old113 ? [] : [['STACK-CHEST-DATA', 'execute if data block -240 101 2 {} run say STACK-CHEST-DATA']]),
  ];
  // The spike's column and the one beside it, block by block.
  const heights = Array.from({ length: HIGH - LOW + 1 }, (_, i) => LOW + i);
  const column = [];
  for (const [label, x] of [['SPIKE', -230], ['FOOT', -229]]) {
    for (const y of heights) for (const b of BLOCKS) column.push(`execute if block ${x} ${y} -7 minecraft:${b} run say ${label}_${y}_${b}`);
  }
  const data = old113 ? [] : heights.map((y) => `execute if data block -230 ${y} -7 {} run say SPIKE_${y}_data`);
  const log = await runServer(dir, java, [...forceload(version, [-256, -16, -208, 16]), 'say LOADED', '', '', ...expected.map((e) => e[1]), ...column, ...data]);
  const said = saidIn(log);
  const blockAt = (label, y) => BLOCKS.find((b) => said.has(`${label}_${y}_${b}`)) ?? '?';
  const spike = heights.map((y) => blockAt('SPIKE', y));
  const foot = heights.map((y) => blockAt('FOOT', y));
  const top = LOW + spike.findLastIndex((b) => b !== 'air' && b !== '?');
  const footTop = LOW + foot.findLastIndex((b) => b !== 'air' && b !== '?');
  const chests = heights.filter((y, i) => spike[i] === 'chest');
  // The platform is y 100 to 102 and the spike rose to 110, with its chest at 106.
  const solid = spike.slice(1, top - LOW + 1).every((b) => b === 'stone' || b === 'chest');
  const smoothed = top > 102 && top < 110 && chests.length === 1 && solid && footTop > 102 && (old113 || said.has(`SPIKE_${chests[0]}_data`));
  console.log(`  smoothing: spike ${LOW}..${HIGH} ${spike.join(' ')}; top ${top}, chest at ${chests.join(',') || 'none'}; foot top ${footTop}: ${smoothed ? 'as expected' : 'not as expected'}`);
  // Under --negative nothing was smoothed: the spike is plain air there.
  const ok = report({ expected, log, negative, extraOk: smoothed }) && (!negative || !smoothed);
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
