// Staging gate: fills, a replace, undo and redo through `cubit stage`,
// across the border of regions -1/-1 and -1/0 (z 0), saved and checked by
// each version's server. Fences placed in a row must join, as the game
// re-fits their shapes on load (1.14 on; 1.13 leaves finished chunks alone).
//
//   node tools/gate/stage.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const any = (word, [x, y, z], blocks) => [word, blocks.map((b) => `execute if block ${x} ${y} ${z} minecraft:${b} run say ${word}`).join('\n')];
const bricks = ['stone_bricks', 'cracked_stone_bricks', 'mossy_stone_bricks'];

await runGates(versions, async (version) => {
  const { dir, world, java, env, old113 } = prepare(out, 'stage', version, Number(process.env.CUBIT_GATE_PORT ?? 25607));
  const steps = [
    ['fill', '-250', '100', '-12', '-227', '108', '11', '60%stone_bricks,30%cracked_stone_bricks,10%mossy_stone_bricks'],
    ['replace', '-250', '100', '-12', '-227', '103', '11', 'stone_bricks', 'glass'],
    ['fill', '-250', '104', '-12', '-227', '104', '11', 'tnt'],
    ['undo'],
    ['redo'],
    ['undo'],
    ['fill', '-250', '110', '-12', '-227', '110', '11', 'gold_block'],
    ['fill', '-240', '111', '-3', '-240', '111', '2', 'oak_fence'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const expected = [
    blockIs('GOLD-NORTH', [-240, 110, -1], 'gold_block'),
    blockIs('GOLD-SOUTH', [-240, 110, 0], 'gold_block'),
    any('FILLED', [-240, 108, 0], bricks),
    any('REPLACED', [-240, 102, 0], ['glass', 'cracked_stone_bricks', 'mossy_stone_bricks']),
    blockIs('NO-PLAIN-BRICKS', [-240, 102, 0], 'stone_bricks', true),
    blockIs('TNT-UNDONE', [-240, 104, 0], 'tnt', true),
    ...(old113
      ? [blockIs('FENCE-THERE', [-240, 111, 0], 'oak_fence')]
      : [blockIs('FENCE-NORTH-JOINED', [-240, 111, -1], 'oak_fence[north=true,south=true]'), blockIs('FENCE-SOUTH-JOINED', [-240, 111, 0], 'oak_fence[north=true,south=true]')]),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -227, 11]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
